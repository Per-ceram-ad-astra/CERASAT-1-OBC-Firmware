//! MPI (science payload) on USART1. Port of `mpi/*.c` and `rtos_tasks/rtos_mpi_tasks.c`.
//!
//! In active (sensing) mode, the MPI streams 160-byte frames. Instead of the C's ISR-filled
//! double buffer, the DMA ring buffer absorbs the stream and [`service_write_mpi_data`] drains it
//! into a 20 KiB buffer that is appended to the science file when full.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use waxsat_obc_logic::config;
use waxsat_obc_logic::eps::EpsChannel;
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping::{self, uptime_ms};
use embassy_time::{Duration, Instant, Timer};
use serde::Serialize;

use crate::shared::Shared;
use crate::uart::{self, Port};
use crate::{fs, gpio};

pub const COMMAND_SUCCESS_RESPONSE_VALUE: u8 = 0xFE;
const RX_TIMEOUT: Duration = Duration::from_millis(2000);
/// C: `MPI_science_buffer_len`.
const SCIENCE_BUFFER_LEN: usize = 20480;
const SYNC_WORD: [u8; 4] = [0x0C, 0xFF, 0xFF, 0x0C];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RxMode {
    CommandMode = 0,
    SensingMode = 1,
    NotListeningToMpi = 2,
}

impl RxMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::CommandMode => "COMMAND_MODE",
            Self::SensingMode => "SENSING_MODE",
            Self::NotListeningToMpi => "NOT_LISTENING_TO_MPI",
        }
    }
    const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::CommandMode,
            1 => Self::SensingMode,
            _ => Self::NotListeningToMpi,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TransceiverState {
    Inactive = 0,
    Mosi = 1,
    Miso = 2,
    Duplex = 3,
}

impl TransceiverState {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Inactive => "INACTIVE",
            Self::Mosi => "MOSI",
            Self::Miso => "MISO",
            Self::Duplex => "DUPLEX",
        }
    }
    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Mosi,
            2 => Self::Miso,
            3 => Self::Duplex,
            _ => Self::Inactive,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum StopReason {
    NotSet = 0,
    TemperatureExceeded = 1,
    Telecommand = 2,
    MaxTimeExceeded = 3,
    SelfCheckDone = 4,
}

impl StopReason {
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotSet => "NOT_SET",
            Self::TemperatureExceeded => "TEMPERATURE_EXCEEDED",
            Self::Telecommand => "TELECOMMAND",
            Self::MaxTimeExceeded => "MAX_TIME_EXCEEDED",
            Self::SelfCheckDone => "SELF_CHECK_DONE",
        }
    }
    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::TemperatureExceeded,
            2 => Self::Telecommand,
            3 => Self::MaxTimeExceeded,
            4 => Self::SelfCheckDone,
            _ => Self::NotSet,
        }
    }
}

static RX_MODE: AtomicU8 = AtomicU8::new(RxMode::NotListeningToMpi as u8);
static TRANSCEIVER: AtomicU8 = AtomicU8::new(TransceiverState::Inactive as u8);
static LAST_STOP_REASON: AtomicU8 = AtomicU8::new(StopReason::NotSet as u8);
pub static SCIENCE_DATA_BYTES_LOST: AtomicU32 = AtomicU32::new(0);
static RECORDING_START_UPTIME_MS: AtomicU32 = AtomicU32::new(0);
/// Set by `disable_active_mode` so the data task drops its partial buffer state.
static RECORDING_GENERATION: AtomicU32 = AtomicU32::new(0);
static FILE_IS_OPEN: AtomicBool = AtomicBool::new(false);
static SCIENCE_FILE: Shared<heapless::String<{ waxsat_obc_logic::littlefs::LFS_MAX_PATH_LENGTH }>> =
    Shared::new(heapless::String::new());

pub fn rx_mode() -> RxMode {
    RxMode::from_u8(RX_MODE.load(Ordering::Relaxed))
}
fn set_rx_mode(m: RxMode) {
    RX_MODE.store(m as u8, Ordering::Relaxed);
}
pub fn transceiver_state() -> TransceiverState {
    TransceiverState::from_u8(TRANSCEIVER.load(Ordering::Relaxed))
}

pub struct Status {
    pub rx_mode: &'static str,
    pub transceiver_state: &'static str,
    pub last_reason_for_stopping: &'static str,
}

pub fn status() -> Status {
    Status {
        rx_mode: rx_mode().name(),
        transceiver_state: transceiver_state().name(),
        last_reason_for_stopping: StopReason::from_u8(LAST_STOP_REASON.load(Ordering::Relaxed))
            .name(),
    }
}

/// C: `MPI_set_transceiver_state()`. EN_TX is active-high, NEN_RX active-low.
pub fn set_transceiver_state(s: TransceiverState) {
    let (tx, rx) = match s {
        TransceiverState::Inactive => (false, false),
        TransceiverState::Mosi => (true, false),
        TransceiverState::Miso => (false, true),
        TransceiverState::Duplex => (true, true),
    };
    gpio::with(|p| {
        p.mpi_en_tx.set_level(tx.into());
        p.mpi_nen_rx.set_level((!rx).into());
    });
    TRANSCEIVER.store(s as u8, Ordering::Relaxed);
}

/// C: return codes of `MPI_send_command_get_response()` and `MPI_validate_command_response()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum MpiError {
    TxFailed,
    RxFailed,
    NoResponse,
    BufferTooSmall,
    ResponseTooShort,
    WrongCommandEcho,
    CommandFailed,
}

impl MpiError {
    /// The C response code for this error.
    pub const fn tcmd_code(self) -> u8 {
        match self {
            Self::TxFailed => 2,
            Self::RxFailed => 3,
            Self::NoResponse => 4,
            Self::BufferTooSmall => 8,
            Self::CommandFailed => 15,
            Self::WrongCommandEcho => 16,
            Self::ResponseTooShort => 17,
        }
    }
}

/// C: `MPI_send_command_get_response()`. Returns the number of response bytes in `rx`.
///
/// # Errors
/// See [`MpiError`].
pub async fn send_command_get_response(tx: &[u8], rx: &mut [u8]) -> Result<usize, MpiError> {
    if rx.len() < tx.len() + 1 {
        return Err(MpiError::BufferTooSmall);
    }
    let mut guard = uart::lock_rx(Port::Mpi).await;
    let rx_half = guard.as_mut().ok_or(MpiError::RxFailed)?;
    set_transceiver_state(TransceiverState::Duplex);
    set_rx_mode(RxMode::CommandMode);
    Timer::after_millis(50).await; // Stabilization delay.
    uart::drain(Port::Mpi, rx_half).await;
    let finish = |r| {
        set_transceiver_state(TransceiverState::Inactive);
        set_rx_mode(RxMode::NotListeningToMpi);
        r
    };
    if uart::write(Port::Mpi, tx).is_err() {
        return finish(Err(MpiError::TxFailed));
    }
    let r = uart::read_until_idle(Port::Mpi, rx_half, rx, RX_TIMEOUT, RX_TIMEOUT).await;
    match r {
        Ok(n) => {
            log_message!(
                LogSystem::Mpi,
                LogSeverity::Debug,
                LogSink::ALL,
                "Blocking MPI response received: rx_buffer_len={}",
                n
            );
            finish(Ok(n))
        }
        Err(_) => {
            log_message!(
                LogSystem::Mpi,
                LogSeverity::Debug,
                LogSink::ALL,
                "Timeout waiting for 1st byte. received_len=0"
            );
            finish(Err(MpiError::NoResponse))
        }
    }
}

/// C: `MPI_validate_command_response()`.
///
/// # Errors
/// See [`MpiError`].
pub fn validate_command_response(command_code: u8, rx: &[u8]) -> Result<(), MpiError> {
    if rx.len() < 2 {
        return Err(MpiError::ResponseTooShort);
    }
    if rx[0] != command_code {
        return Err(MpiError::WrongCommandEcho);
    }
    if rx[1] != COMMAND_SUCCESS_RESPONSE_VALUE {
        return Err(MpiError::CommandFailed);
    }
    Ok(())
}

async fn set_power(on: bool) {
    let verb = if on { "on" } else { "off" };
    for (ch, name) in [(EpsChannel::Mpi5v, "5v"), (EpsChannel::Mpi12v, "12v")] {
        if let Err(e) = crate::eps::set_channel_enabled(ch, on).await {
            log_message!(
                LogSystem::Mpi,
                LogSeverity::Warning,
                LogSink::ALL,
                "MPI {} could not be powered {} (EPS_set_channel_enabled->{})",
                name,
                verb,
                e
            );
        }
    }
}

fn science_file_append(data: &[u8]) -> Result<(), waxsat_obc_logic::littlefs::LfsError> {
    let path = SCIENCE_FILE.try_with(|p| p.clone()).unwrap_or_default();
    fs::with(|fs| {
        fs.ensure_mounted()?;
        fs.append_file(&path, data)
    })
}

/// `{"uptime_ms":..,"timestamp":"..","datetime":"..","timestamp_ms":..}` with an optional prefix
/// field (the header has `"mpi_start":1`).
fn timestamp_json(prefix: &str) -> heapless::String<200> {
    use core::fmt::Write;
    let up = uptime_ms();
    let ts = timekeeping::convert_uptime_to_unix_epoch_time_ms(up);
    let src = timekeeping::last_sync_source();
    let mut s = heapless::String::new();
    let _ = write!(
        s,
        "{{{}\"uptime_ms\":{},\"timestamp\":\"{}\",\"datetime\":\"{}\",\"timestamp_ms\":{}}}",
        prefix,
        up,
        timekeeping::format_timestamp_str(up, src),
        timekeeping::format_utc_datetime_str(ts, src),
        ts
    );
    s
}

/// C: `MPI_enable_active_mode()`. Returns the C error code on failure.
///
/// # Errors
/// 5 if the file couldn't be prepared, 4 if the start command failed.
pub async fn enable_active_mode(output_file_path: &str) -> Result<(), u8> {
    // C: MPI_prepare_to_receive_data()
    set_power(true).await;
    let start = Instant::now();
    if FILE_IS_OPEN.load(Ordering::Relaxed) {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Warning,
            LogSink::all_except(LogSink::FILE),
            "Old File successfully closed"
        );
    }
    SCIENCE_FILE.try_with(|p| {
        p.clear();
        let _ = p.push_str(output_file_path);
    });
    let header = timestamp_json("\"mpi_start\":1,");
    if let Err(e) = science_file_append(header.as_bytes()) {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Warning,
            LogSink::all_except(LogSink::FILE),
            "Error opening / creating file: {} ({})",
            output_file_path,
            e
        );
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Error,
            LogSink::ALL,
            "MPI could not be powered on (MPI_prepare_to_receive_data err: {})",
            e
        );
        return Err(5);
    }
    FILE_IS_OPEN.store(true, Ordering::Relaxed);
    log_message!(
        LogSystem::Mpi,
        LogSeverity::Normal,
        LogSink::all_except(LogSink::FILE),
        "Opened/created file: {}",
        output_file_path
    );
    // Give the MPI 5 s from power-on to boot.
    if let Some(left) = Duration::from_millis(5000).checked_sub(start.elapsed()) {
        Timer::after(left).await;
    }

    set_transceiver_state(TransceiverState::Mosi);
    Timer::after_millis(50).await;
    if let Err(e) = uart::write(Port::Mpi, &[0x54, 0x43, 0x13]) {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Error,
            LogSink::ALL,
            "MPI HAL_UART_Transmit error ({:?})",
            e
        );
        return Err(4);
    }
    // MISO uses less power than DUPLEX.
    set_transceiver_state(TransceiverState::Miso);
    SCIENCE_DATA_BYTES_LOST.store(0, Ordering::Relaxed);
    RECORDING_START_UPTIME_MS.store(uptime_ms(), Ordering::Relaxed);
    RECORDING_GENERATION.fetch_add(1, Ordering::Relaxed);
    set_rx_mode(RxMode::SensingMode);
    Ok(())
}

/// C: `MPI_disable_active_mode()`.
///
/// # Errors
/// 1 if not in sensing mode, 2 if the footer couldn't be written.
pub async fn disable_active_mode(reason: StopReason) -> Result<(), u8> {
    set_power(false).await;
    LAST_STOP_REASON.store(reason as u8, Ordering::Relaxed);
    set_transceiver_state(TransceiverState::Inactive);
    if rx_mode() != RxMode::SensingMode {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Warning,
            LogSink::ALL,
            "MPI stop command called when not currently in sensing mode. Can't close file."
        );
        set_rx_mode(RxMode::NotListeningToMpi);
        return Err(1);
    }
    set_rx_mode(RxMode::NotListeningToMpi);
    // Let the data task flush what it has buffered before the footer goes on.
    flush_pending().await;
    let lost = SCIENCE_DATA_BYTES_LOST.load(Ordering::Relaxed);
    let took = uptime_ms().wrapping_sub(RECORDING_START_UPTIME_MS.load(Ordering::Relaxed));
    let footer = crate::tcmd::OwnedMessage::new(format_args!(
        "{{\"data_lost_bytes\": {}, \"time_taken_ms\": {}, \"reason_for_stopping\": \"{}\" }}",
        lost,
        took,
        reason.name()
    ));
    let r = science_file_append(footer.message.as_bytes());
    FILE_IS_OPEN.store(false, Ordering::Relaxed);
    if let Err(e) = r {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Error,
            LogSink::ALL,
            "MPI stop: Error closing file: {}",
            e
        );
        return Err(2);
    }
    let path = SCIENCE_FILE.try_with(|p| p.clone()).unwrap_or_default();
    let size = fs::with(|fs| fs.file_size(&path)).map_or(-1, |s| s as i64);
    log_message!(
        LogSystem::Mpi,
        LogSeverity::Normal,
        LogSink::ALL,
        "{{\"data_stored_bytes\": {}, \"data_lost_bytes\": {}, \"time_taken_ms\": {}, \"reason_for_stopping\": \"{}\" }}",
        size,
        lost,
        took,
        reason.name()
    );
    Ok(())
}

// ---------------------------------------------------------------- science data task

struct ScienceBuffer {
    data: [u8; SCIENCE_BUFFER_LEN],
    len: usize,
    generation: u32,
}

static SCIENCE_BUFFER: Shared<ScienceBuffer> = Shared::new(ScienceBuffer {
    data: [0; SCIENCE_BUFFER_LEN],
    len: 0,
    generation: 0,
});

/// Average board temperature (cC) over the frames in `buf`, or `None` if there are no frames.
/// The C: `read_avg_temperature_cC_from_mpi_data_buffer()` (same scaling, incl. its known issue #667).
pub fn avg_temperature_cc(buf: &[u8]) -> Option<i32> {
    let (mut sum, mut count) = (0i64, 0i64);
    for i in 0..buf.len().saturating_sub(7) {
        if buf[i..i + 4] == SYNC_WORD {
            let raw = i16::from_be_bytes([buf[i + 6], buf[i + 7]]);
            // C: (raw_temp * 100U) / 128U, i.e. unsigned arithmetic on the sign-extended value.
            let t = (i32::from(raw) as u32).wrapping_mul(100) / 128;
            sum += i64::from(t as i32);
            count += 1;
        }
    }
    (count > 0).then(|| (sum / count) as i32)
}

/// Write the buffered data plus a timestamp; returns the buffer's average temperature.
fn write_buffer_to_file() -> Option<i32> {
    SCIENCE_BUFFER
        .try_with(|b| {
            if b.len == 0 {
                return None;
            }
            let start = Instant::now();
            let data = &b.data[..b.len];
            let temp = avg_temperature_cc(data);
            match science_file_append(data)
                .and_then(|()| science_file_append(timestamp_json("").as_bytes()))
            {
                Ok(()) => log_message!(
                    LogSystem::Mpi,
                    LogSeverity::Debug,
                    LogSink::ALL,
                    "MPI Task: Successfully wrote {} bytes to file in {}ms",
                    b.len,
                    start.elapsed().as_millis()
                ),
                Err(e) => log_message!(
                    LogSystem::Mpi,
                    LogSeverity::Warning,
                    LogSink::ALL,
                    "MPI Task: Error writing to file: {}",
                    e
                ),
            }
            b.len = 0;
            temp
        })
        .flatten()
}

async fn flush_pending() {
    // Drain what is left in the ring buffer, then write it out.
    if let Some(rx) = uart::lock_rx(Port::Mpi).await.as_mut() {
        let mut chunk = [0u8; 256];
        loop {
            let n = uart::read_some(Port::Mpi, rx, &mut chunk, Duration::from_ticks(0)).await;
            if n == 0 || !append_to_buffer(&chunk[..n]) {
                break;
            }
        }
    }
    write_buffer_to_file();
}

/// Returns false (and counts the loss) if the buffer is full.
fn append_to_buffer(data: &[u8]) -> bool {
    SCIENCE_BUFFER
        .try_with(|b| {
            let room = SCIENCE_BUFFER_LEN - b.len;
            let n = room.min(data.len());
            b.data[b.len..b.len + n].copy_from_slice(&data[..n]);
            b.len += n;
            if n < data.len() {
                SCIENCE_DATA_BYTES_LOST.fetch_add((data.len() - n) as u32, Ordering::Relaxed);
                uart::track_buffer_full(Port::Mpi);
            }
            n == data.len()
        })
        .unwrap_or(false)
}

/// C: `TASK_service_write_mpi_data`.
#[embassy_executor::task]
pub async fn service_write_mpi_data() {
    Timer::after_secs(5).await;
    let mut chunk = [0u8; 512];
    loop {
        if rx_mode() != RxMode::SensingMode {
            Timer::after_millis(100).await;
            continue;
        }
        let generation = RECORDING_GENERATION.load(Ordering::Relaxed);
        SCIENCE_BUFFER.try_with(|b| {
            if b.generation != generation {
                b.generation = generation;
                b.len = 0;
            }
        });
        // Short locks, so command exchanges and `disable_active_mode` can get in.
        let n = match uart::lock_rx(Port::Mpi).await.as_mut() {
            Some(rx) => {
                uart::read_some(Port::Mpi, rx, &mut chunk, Duration::from_millis(100)).await
            }
            None => 0,
        };
        if rx_mode() != RxMode::SensingMode {
            continue;
        }
        append_to_buffer(&chunk[..n]);
        let full = SCIENCE_BUFFER
            .try_with(|b| b.len == SCIENCE_BUFFER_LEN)
            .unwrap_or(false);
        if full {
            if let Some(t) = write_buffer_to_file() {
                log_message!(
                    LogSystem::Mpi,
                    LogSeverity::Debug,
                    LogSink::ALL,
                    "MPI Task: Last avg temperature: {} cC",
                    t
                );
                let max_c = config::MPI_max_temperature_shutoff_celcius.get() as i32;
                if max_c > 0 && t > max_c * 100 {
                    log_message!(
                        LogSystem::Mpi,
                        LogSeverity::Warning,
                        LogSink::ALL,
                        "MPI Task: Temperature exceeded maximum limit ({} cC > {} cC), stopping.",
                        t,
                        max_c * 100
                    );
                    let _ = disable_active_mode(StopReason::TemperatureExceeded).await;
                    continue;
                }
            }
        }
        let max_s = config::MPI_max_recording_duration_sec.get();
        let dur_s =
            uptime_ms().wrapping_sub(RECORDING_START_UPTIME_MS.load(Ordering::Relaxed)) / 1000;
        if max_s > 0 && dur_s > max_s {
            log_message!(
                LogSystem::Mpi,
                LogSeverity::Warning,
                LogSink::ALL,
                "MPI Task: Recording duration exceeded maximum limit ({} s > {} s), stopping.",
                dur_s,
                max_s
            );
            let _ = disable_active_mode(StopReason::MaxTimeExceeded).await;
        }
    }
}

/// C: `MPI_validate_science_data_file()`. Returns 0 on success, else the C error code.
pub fn validate_science_data_file(path: &str) -> u8 {
    let size = match fs::with(|fs| fs.file_size(path)) {
        Ok(s) => s,
        Err(e) => {
            log_message!(
                LogSystem::Mpi,
                LogSeverity::Error,
                LogSink::ALL,
                "LFS_file_size() failed for file {} with error code {}",
                path,
                e
            );
            return 10;
        }
    };
    if size < 20000 {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Error,
            LogSink::ALL,
            "File size is too small: {} bytes. Expected at least 20_000 bytes.",
            size
        );
        return 20;
    }
    let count = crate::tcmd::fs::fs_count_occurrences(path, &SYNC_WORD).map_or(0, |c| c.count);
    let expected = size / 160;
    let (lo, hi) = (expected * 8 / 10, expected * 12 / 10);
    if !(lo..=hi).contains(&count) {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Error,
            LogSink::ALL,
            "Sync word count is invalid: found {} sync words, expected {} sync words in {} bytes ({} to {}).",
            count,
            expected,
            size,
            lo,
            hi
        );
        return 30;
    }
    0
}

pub fn last_stop_reason() -> StopReason {
    StopReason::from_u8(LAST_STOP_REASON.load(Ordering::Relaxed))
}
