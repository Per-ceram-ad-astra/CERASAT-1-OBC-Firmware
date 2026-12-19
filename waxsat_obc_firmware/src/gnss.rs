//! GNSS receiver (NovAtel OEM7) on USART3. Port of `gnss_receiver/*.c`.
//!
//! The C gated the per-byte RX interrupt off by default because the receiver can spam null bytes
//! and lock up an interrupt-per-byte system. Here RX is DMA into a ring buffer (no per-byte
//! interrupts), so "RX enabled" is just whether received data is kept or discarded.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use waxsat_obc_logic::gnss::{ends_with_checksum, parse_timea_to_unix_ms};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping::{self, TimeSyncSource, uptime_ms};
use embassy_time::{Duration, Instant, Timer};

use crate::shared::Shared;
use crate::uart::{self, Port};
use crate::{fs, gpio};

const RX_TIMEOUT_BEFORE_FIRST_BYTE: Duration = Duration::from_millis(800);
const RX_TIMEOUT_BETWEEN_BYTES: Duration = Duration::from_millis(2500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RxMode {
    CommandMode = 0,
    FirehoseMode = 1,
    Disabled = 2,
}

impl RxMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::CommandMode => "COMMAND_MODE",
            Self::FirehoseMode => "FIREHOSE_MODE",
            Self::Disabled => "DISABLED",
        }
    }
    const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::CommandMode,
            1 => Self::FirehoseMode,
            _ => Self::Disabled,
        }
    }
}

static RX_MODE: AtomicU8 = AtomicU8::new(RxMode::Disabled as u8);
static RX_ENABLED: AtomicBool = AtomicBool::new(false);
pub static FIREHOSE_BYTES_LOST: AtomicU32 = AtomicU32::new(0);
static RECORDING_START_UPTIME_MS: AtomicU32 = AtomicU32::new(0);
static FIREHOSE_FILE: Shared<heapless::String<{ waxsat_obc_logic::littlefs::LFS_MAX_PATH_LENGTH }>> =
    Shared::new(heapless::String::new());

pub fn rx_mode() -> RxMode {
    RxMode::from_u8(RX_MODE.load(Ordering::Relaxed))
}
fn set_rx_mode(m: RxMode) {
    RX_MODE.store(m as u8, Ordering::Relaxed);
}
pub fn rx_mode_name() -> &'static str {
    rx_mode().name()
}
/// C: `UART_gnss_uart_interrupt_enabled`.
pub fn is_rx_enabled() -> bool {
    RX_ENABLED.load(Ordering::Relaxed)
}

/// C: `GNSS_send_cmd_get_response()`. Sends `cmd` + CRLF and collects the response until a
/// `*checksum` line ending, an idle gap, or `rx` is full. Returns the length in `rx`.
///
/// # Errors
/// 1 = transmit failed, 2 = no response.
pub async fn send_cmd_get_response(
    cmd: &[u8],
    rx: &mut [u8],
    remove_null_bytes: bool,
) -> Result<usize, u8> {
    let mode_at_start = rx_mode();
    if mode_at_start == RxMode::FirehoseMode {
        store_firehose_data_to_file().await;
    }
    set_rx_mode(RxMode::CommandMode);
    let r = exchange(cmd, rx, remove_null_bytes).await;
    set_rx_mode(mode_at_start);
    RX_ENABLED.store(mode_at_start == RxMode::FirehoseMode, Ordering::Relaxed);
    r
}

async fn exchange(cmd: &[u8], rx: &mut [u8], remove_null_bytes: bool) -> Result<usize, u8> {
    let mut guard = uart::lock_rx(Port::Gnss).await;
    let Some(port) = guard.as_mut() else {
        return Err(1);
    };
    uart::drain(Port::Gnss, port).await;
    if let Err(e) = uart::write(Port::Gnss, cmd).and_then(|()| uart::write(Port::Gnss, b"\r\n")) {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Warning,
            LogSink::ALL,
            "GNSS ERROR: tx failed ({:?})",
            e
        );
        return Err(1);
    }
    RX_ENABLED.store(true, Ordering::Relaxed);
    let start = Instant::now();
    let mut n = 0;
    while n < rx.len() {
        let timeout = if n == 0 {
            match RX_TIMEOUT_BEFORE_FIRST_BYTE.checked_sub(start.elapsed()) {
                Some(t) => t,
                None => break,
            }
        } else {
            RX_TIMEOUT_BETWEEN_BYTES
        };
        let got = uart::read_some(Port::Gnss, port, &mut rx[n..], timeout).await;
        if got == 0 {
            break;
        }
        n += got;
        if ends_with_checksum(&rx[..n]) {
            break;
        }
    }
    RX_ENABLED.store(false, Ordering::Relaxed);
    if n == 0 {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Warning,
            LogSink::ALL,
            "GNSS ERROR: Timeout before receiving any data"
        );
        return Err(2);
    }
    if n >= rx.len() {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Warning,
            LogSink::ALL,
            "GNSS: Received more data (>={} bytes) than rx_buf_max_size",
            n
        );
    }
    if remove_null_bytes {
        let mut w = 0;
        for i in 0..n {
            if rx[i] != 0 {
                rx[w] = rx[i];
                w += 1;
            }
        }
        if w < n {
            log_message!(
                LogSystem::Gnss,
                LogSeverity::Debug,
                LogSink::ALL,
                "GNSS: Removed {} null bytes from response, {} bytes remain",
                n - w,
                w
            );
        }
        n = w;
    }
    Ok(n)
}

/// C: `GNSS_set_obc_time_based_on_gnss_time_uart()`.
///
/// # Errors
/// 1 = request failed, 2 = unparseable response.
pub async fn set_obc_time_based_on_gnss_time_uart() -> Result<(), u8> {
    let mut rx = [0u8; 230];
    let n = send_cmd_get_response(b"log timea once", &mut rx, true)
        .await
        .map_err(|e| {
            log_message!(
                LogSystem::Gnss,
                LogSeverity::Error,
                LogSink::ALL,
                "GNSS TIMEA request failed (cmd_response={})",
                e
            );
            1u8
        })?;
    let s = core::str::from_utf8(&rx[..n]).unwrap_or("");
    let t = parse_timea_to_unix_ms(s).ok_or_else(|| {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Error,
            LogSink::ALL,
            "Failed to parse GNSS TIMEA response: {}",
            s
        );
        2u8
    })?;
    timekeeping::set_current_unix_epoch_time_ms(t, TimeSyncSource::GnssUart);
    Ok(())
}

fn pps_is_high() -> bool {
    gpio::with(|p| p.gnss_pps.is_high()).unwrap_or(true)
}

/// C: `GNSS_set_obc_time_based_on_gnss_pps()`. Rounds OBC time to the nearest second on the PPS
/// falling edge (PPSCONTROL ENABLE NEGATIVE).
///
/// # Errors
/// 1 = PPS pin not idle-high, 5 = no pulse within 5 s.
pub async fn set_obc_time_based_on_gnss_pps() -> Result<(), u8> {
    if let Err(e) = uart::write(Port::Gnss, b"PPSCONTROL ENABLE NEGATIVE\r\n") {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Warning,
            LogSink::ALL,
            "GNSS PPS command failed (UART tx={:?})",
            e
        );
    }
    Timer::after_millis(250).await;
    // Validation: the pin idles high; a sustained low means no PPS signal.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(250) {
        if !pps_is_high() {
            Timer::after_millis(10).await;
            if !pps_is_high() {
                log_message!(
                    LogSystem::Gnss,
                    LogSeverity::Error,
                    LogSink::ALL,
                    "PPS pin validation failed"
                );
                return Err(1);
            }
        }
        Timer::after_millis(10).await;
    }
    // Busy-poll for the edge, for timing precision (as the C did).
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(5000) {
        if !pps_is_high() {
            let now = timekeeping::get_current_unix_epoch_time_ms();
            timekeeping::set_current_unix_epoch_time_ms(
                (now + 500) / 1000 * 1000,
                TimeSyncSource::GnssPps,
            );
            return Ok(());
        }
    }
    log_message!(
        LogSystem::Gnss,
        LogSeverity::Error,
        LogSink::ALL,
        "GNSS PPS adjustment timeout"
    );
    Err(5)
}

// ---------------------------------------------------------------- firehose storage

fn firehose_append(data: &[u8]) -> Result<(), waxsat_obc_logic::littlefs::LfsError> {
    let path = FIREHOSE_FILE.try_with(|p| p.clone()).unwrap_or_default();
    fs::with(|fs| {
        fs.ensure_mounted()?;
        fs.append_file(&path, data)
    })
}

/// C: `GNSS_enable_firehose_storage_mode()`.
///
/// # Errors
/// 5 if the file couldn't be opened.
pub async fn enable_firehose_storage_mode(path: &str) -> Result<(), u8> {
    FIREHOSE_FILE.try_with(|p| {
        p.clear();
        let _ = p.push_str(path);
    });
    let up = uptime_ms();
    let ts = timekeeping::convert_uptime_to_unix_epoch_time_ms(up);
    let src = timekeeping::last_sync_source();
    let header = crate::tcmd::OwnedMessage::new(format_args!(
        "{{\"gnss_start\":1,\"uptime_ms\":{},\"timestamp\":\"{}\",\"datetime\":\"{}\",\"timestamp_ms\":{}}}\n",
        up,
        timekeeping::format_timestamp_str(up, src),
        timekeeping::format_utc_datetime_str(ts, src),
        ts
    ));
    if let Err(e) = firehose_append(header.message.as_bytes()) {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Error,
            LogSink::ALL,
            "GNSS firehose: Error opening / creating file: {} ({})",
            path,
            e
        );
        return Err(5);
    }
    log_message!(
        LogSystem::Gnss,
        LogSeverity::Normal,
        LogSink::all_except(LogSink::FILE),
        "Opened/created file: {}",
        path
    );
    if let Some(rx) = uart::lock_rx(Port::Gnss).await.as_mut() {
        uart::drain(Port::Gnss, rx).await;
    }
    FIREHOSE_BYTES_LOST.store(0, Ordering::Relaxed);
    RECORDING_START_UPTIME_MS.store(uptime_ms(), Ordering::Relaxed);
    set_rx_mode(RxMode::FirehoseMode);
    RX_ENABLED.store(true, Ordering::Relaxed);
    Ok(())
}

/// C: `GNSS_disable_firehose_storage_mode()`.
///
/// # Errors
/// 1 if not in firehose mode, 2 if the footer couldn't be written.
pub async fn disable_firehose_storage_mode(reason: &str) -> Result<(), u8> {
    if rx_mode() != RxMode::FirehoseMode {
        RX_ENABLED.store(false, Ordering::Relaxed);
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Warning,
            LogSink::ALL,
            "GNSS stop command called when not currently in firehose mode. Can't close file."
        );
        set_rx_mode(RxMode::Disabled);
        return Err(1);
    }
    store_firehose_data_to_file().await;
    RX_ENABLED.store(false, Ordering::Relaxed);
    set_rx_mode(RxMode::Disabled);
    let lost = FIREHOSE_BYTES_LOST.load(Ordering::Relaxed);
    let took = uptime_ms().wrapping_sub(RECORDING_START_UPTIME_MS.load(Ordering::Relaxed));
    let footer = crate::tcmd::OwnedMessage::new(format_args!(
        "\n{{\"data_lost_bytes\": {}, \"time_taken_ms\": {}, \"reason_for_stopping\": \"{}\" }}",
        lost, took, reason
    ));
    if let Err(e) = firehose_append(footer.message.as_bytes()) {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Error,
            LogSink::ALL,
            "GNSS firehose stop: Error closing file: {}",
            e
        );
        return Err(2);
    }
    let path = FIREHOSE_FILE.try_with(|p| p.clone()).unwrap_or_default();
    let size = fs::with(|fs| fs.file_size(&path)).map_or(-1, |s| s as i64);
    log_message!(
        LogSystem::Gnss,
        LogSeverity::Normal,
        LogSink::ALL,
        "{{\"data_stored_bytes\": {}, \"data_lost_bytes\": {}, \"time_taken_ms\": {}, \"reason_for_stopping\": \"{}\" }}",
        size,
        lost,
        took,
        reason
    );
    Ok(())
}

/// C: `GNSS_subtask_store_firehose_data_to_file()`. Moves received data into the firehose file.
pub async fn store_firehose_data_to_file() {
    if rx_mode() != RxMode::FirehoseMode {
        return;
    }
    let mut buf = [0u8; 1024];
    let n = match uart::lock_rx(Port::Gnss).await.as_mut() {
        Some(rx) => {
            let mut n = 0;
            while n < buf.len() {
                let got =
                    uart::read_some(Port::Gnss, rx, &mut buf[n..], Duration::from_ticks(0)).await;
                if got == 0 {
                    break;
                }
                n += got;
            }
            n
        }
        None => 0,
    };
    if n == 0 {
        return;
    }
    match firehose_append(&buf[..n]) {
        Ok(()) => log_message!(
            LogSystem::Gnss,
            LogSeverity::Debug,
            LogSink::ALL,
            "GNSS firehose: Successfully wrote {} bytes.",
            n
        ),
        Err(e) => {
            FIREHOSE_BYTES_LOST.fetch_add(n as u32, Ordering::Relaxed);
            log_message!(
                LogSystem::Gnss,
                LogSeverity::Error,
                LogSink::ALL,
                "GNSS firehose: Error writing to file: {}",
                e
            );
        }
    }
}

/// Discard data received while not listening (keeps the ring buffer from overflowing into
/// spurious overrun errors). Called by background upkeep.
pub async fn discard_unwanted_rx() {
    if rx_mode() == RxMode::Disabled {
        if let Some(rx) = uart::try_lock_rx(Port::Gnss)
            .as_deref_mut()
            .and_then(Option::as_mut)
        {
            uart::drain(Port::Gnss, rx).await;
        }
    }
}
