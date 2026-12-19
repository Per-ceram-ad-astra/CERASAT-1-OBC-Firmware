//! ADCS (CubeSpace CubeADCS) on I2C1. Port of `adcs_drivers/adcs_internal_drivers.c` and
//! `adcs_drivers/adcs_commands.c`. Errors are the C status codes (`u8`, never 0).

use waxsat_obc_logic::adcs::{
    self as a, CmdAck, ConversionProgress, DownloadBlockReady, FileInfo, I2C_ADDRESS, POWER_OFF,
    POWER_SAME, SD_LOG_BITFIELD_LENGTH_BYTES, crc8, id,
};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::{log_message, timekeeping};
use embassy_time::{Duration, Instant, Timer, block_for};

use crate::i2c::{self, I2cError};
use crate::{fs, watchdog};

pub type AdcsResult<T> = Result<T, u8>;

const CHECKSUM_TIMEOUT_TRIES: u16 = 100;
const PROCESSED_TIMEOUT_TRIES: u16 = 1000;
const FILE_POINTER_TIMEOUT: Duration = Duration::from_millis(60_000);
const FILE_DOWNLOAD_TIMEOUT: Duration = Duration::from_millis(290_000);
pub const COMMISSIONING_DELAY: Duration = Duration::from_millis(300);
const JPG_CONVERSION_POLLING_INTERVAL: Duration = Duration::from_millis(50);
const JPG_CONVERT_TIMEOUT_TRIES: u16 = 255;

/// Longest frame (ADCS configuration, ID 26/204).
pub const MAX_FRAME_LEN: usize = 504;

const NO_LOG_FILE: LogSink = LogSink::all_except(LogSink::FILE);

fn hal(r: Result<(), I2cError>) -> AdcsResult<()> {
    // C HAL status codes: HAL_ERROR = 1, HAL_BUSY = 2.
    r.map_err(|e| match e {
        I2cError::Hardware => 1,
        I2cError::Busy => 2,
    })
}

/// C: `ADCS_send_i2c_telecommand` (register write: id, data, optional CRC8).
fn send_telecommand(cmd: u8, data: &[u8], checksum: bool) -> AdcsResult<()> {
    let mut buf = [0u8; MAX_FRAME_LEN + 2];
    buf[0] = cmd;
    buf[1..=data.len()].copy_from_slice(data);
    let mut n = data.len() + 1;
    if checksum {
        buf[n] = crc8(data);
        n += 1;
    }
    hal(i2c::write(&i2c::I2C1, I2C_ADDRESS, &buf[..n]))
}

/// C: `ADCS_send_i2c_telemetry_request` (register read of `out.len()` bytes plus CRC8).
fn send_telemetry_request(tlm: u8, out: &mut [u8]) -> AdcsResult<()> {
    let n = out.len();
    let mut buf = [0u8; MAX_FRAME_LEN + 1];
    hal(i2c::write_read(
        &i2c::I2C1,
        I2C_ADDRESS,
        &[tlm],
        &mut buf[..=n],
    ))?;
    out.copy_from_slice(&buf[..n]);
    if buf[n] == crc8(out) {
        Ok(())
    } else {
        Err(a::ERROR_FLAG_CRC)
    }
}

/// C: `ADCS_i2c_request_telemetry_and_check`: retries CRC failures.
pub fn request_telemetry(tlm: u8, out: &mut [u8]) -> AdcsResult<()> {
    let mut r = send_telemetry_request(tlm, out);
    let mut tries = 0;
    while r == Err(a::ERROR_FLAG_CRC) && tries < CHECKSUM_TIMEOUT_TRIES {
        r = send_telemetry_request(tlm, out);
        tries += 1;
    }
    r
}

/// Request a telemetry frame of `len` bytes and unpack it.
pub fn tlm<T>(tlm_id: u8, len: usize, unpack: impl FnOnce(&[u8]) -> T) -> AdcsResult<T> {
    let mut b = [0u8; 72];
    request_telemetry(tlm_id, &mut b[..len])?;
    Ok(unpack(&b[..len]))
}

fn read_ack() -> AdcsResult<CmdAck> {
    tlm(id::TLM_COMMAND_ACK, 4, CmdAck::from_bytes)
}

/// C: `ADCS_cmd_ack`: the comms error, else the ack's error flag (0 = ok).
pub fn cmd_ack() -> (CmdAck, u8) {
    match read_ack() {
        Ok(ack) => (ack, ack.error_flag),
        Err(e) => (CmdAck::default(), e),
    }
}

/// C: `ADCS_i2c_send_command_and_check`: send, wait for "processed", resend on CRC errors.
pub fn command_ex(cmd: u8, data: &[u8], checksum: bool) -> AdcsResult<()> {
    let mut ack = CmdAck::default();
    for _ in 0..CHECKSUM_TIMEOUT_TRIES {
        send_telecommand(cmd, data, checksum)?;
        ack.processed = 0;
        let mut tries = 0;
        while ack.processed == 0 {
            let (new, status) = cmd_ack();
            ack = new;
            tries += 1;
            if tries > PROCESSED_TIMEOUT_TRIES {
                return Err(5);
            }
            if status != 0 && status != a::ERROR_FLAG_CRC {
                return Err(status);
            }
        }
        if ack.error_flag != a::ERROR_FLAG_CRC {
            break;
        }
    }
    block_for(Duration::from_millis(4));
    let (ack, status) = cmd_ack();
    if status != 0 && status != a::ERROR_FLAG_CRC {
        return Err(status);
    }
    if ack.error_flag == 0 {
        Ok(())
    } else {
        Err(ack.error_flag)
    }
}

pub fn command(cmd: u8, data: &[u8]) -> AdcsResult<()> {
    command_ex(cmd, data, true)
}

/// Bootloader commands are a bare id byte (C: `HAL_I2C_Master_Transmit`).
pub fn bootloader_raw(cmd: u8) -> AdcsResult<()> {
    hal(i2c::write(&i2c::I2C1, I2C_ADDRESS, &[cmd]))
}

/// C: `ADCS_initialize`.
pub fn init() {
    let _ = fs::with(|fs| fs.make_dir("ADCS"));
}

pub fn reset() -> AdcsResult<()> {
    // The ADCS resets before it can ack, so no ack check (C uses the unchecked send too).
    send_telecommand(id::RESET, &[a::MAGIC_NUMBER], true)
}

pub fn get_identification() -> AdcsResult<a::Identification> {
    tlm(id::TLM_IDENTIFICATION, 8, a::Identification::from_bytes)
}

pub fn get_communication_status() -> AdcsResult<a::CommsStatus> {
    tlm(id::TLM_SATSTATE_COMM_STATUS, 6, a::CommsStatus::from_bytes)
}

pub fn get_estimated_attitude_angles() -> AdcsResult<a::EstimatedAttitudeAngles> {
    tlm(
        id::TLM_ESTIMATED_ATTITUDE_ANGLES,
        6,
        a::EstimatedAttitudeAngles::from_bytes,
    )
}

pub fn get_current_state_1() -> AdcsResult<a::CurrentState1> {
    tlm(id::TLM_ADCS_STATE, 6, a::CurrentState1::from_bytes)
}

pub fn set_run_mode(mode: u8) -> AdcsResult<()> {
    command(id::ADCS_RUN_MODE, &[mode])
}

pub fn clear_errors() -> AdcsResult<()> {
    command(id::CLEAR_ERRORS, &[192])
}

pub fn attitude_control_mode(mode: u8, timeout_s: u16) -> AdcsResult<()> {
    let t = timeout_s.to_le_bytes();
    command(id::SET_ATTITUDE_CONTROL_MODE, &[mode, t[0], t[1]])
}

pub fn attitude_estimation_mode(mode: u8) -> AdcsResult<()> {
    command(id::SET_ATTITUDE_ESTIMATION_MODE, &[mode])
}

/// Power-select values in C `ADCS_set_power_control` argument order.
pub fn set_power_control(p: [u8; 10]) -> AdcsResult<()> {
    command(id::SET_ADCS_POWER_CONTROL, &a::power_control_bytes(p))
}

/// C: `ADCS_synchronize_unix_time`.
pub fn synchronize_unix_time() -> AdcsResult<()> {
    command(
        id::SET_CURRENT_UNIX_TIME,
        &a::unix_time_bytes(timekeeping::get_current_unix_epoch_time_ms()),
    )
}

/// C: `ADCS_set_sd_log_config` (which_log 1 or 2, else error 7).
pub fn set_sd_log_config(
    which_log: u8,
    mask: &[u8; SD_LOG_BITFIELD_LENGTH_BYTES],
    period_s: u16,
    which_sd: u8,
) -> AdcsResult<()> {
    let cmd = match which_log {
        1 => id::SET_SD_LOG1_CONFIG,
        2 => id::SET_SD_LOG2_CONFIG,
        _ => return Err(7),
    };
    command(cmd, &a::sd_log_config_bytes(mask, period_s, which_sd))
}

pub fn get_sd_log_config(which_log: u8) -> AdcsResult<a::SdLogConfig> {
    let tlm_id = match which_log {
        1 => id::TLM_GET_SD_LOG1_CONFIG,
        2 => id::TLM_GET_SD_LOG2_CONFIG,
        _ => return Err(7),
    };
    tlm(tlm_id, 13, |d| a::SdLogConfig::from_bytes(d, which_log))
}

/// C: `ADCS_disable_SD_logging`.
pub fn disable_sd_logging() -> AdcsResult<()> {
    let none = [0u8; SD_LOG_BITFIELD_LENGTH_BYTES];
    set_sd_log_config(1, &none, 0, 0)?;
    set_sd_log_config(2, &none, 0, 0)
}

/// C: `ADCS_disable_peripherals_and_SD_logs_with(out)_stabilisation` (both are identical in C).
pub fn disable_peripherals_and_sd_logs() -> AdcsResult<()> {
    set_power_control([
        POWER_SAME, POWER_SAME, POWER_OFF, POWER_OFF, POWER_OFF, POWER_OFF, POWER_OFF, POWER_OFF,
        POWER_OFF, POWER_OFF,
    ])?;
    disable_sd_logging()
}

// ---------------------------------------------------------------- SD card files

fn get_file_info() -> AdcsResult<FileInfo> {
    tlm(id::TLM_FILE_INFO, 12, FileInfo::from_bytes)
}

/// Run a file-list pointer command; on failure, only an ack error flag aborts (as in C).
async fn file_pointer_command(cmd: u8, delay_ms: u64) -> AdcsResult<()> {
    let r = command(cmd, &[]);
    Timer::after_millis(delay_ms).await;
    if r.is_err() {
        let (ack, _) = cmd_ack();
        if ack.error_flag != 0 {
            return Err(ack.error_flag);
        }
    }
    Ok(())
}

/// Move the file-list pointer to `index` and return that file's info.
async fn seek_file_index(index: u16) -> AdcsResult<FileInfo> {
    if index > 255 {
        log_message!(
            LogSystem::Adcs,
            LogSeverity::Error,
            NO_LOG_FILE,
            "File index is greater than 255. Aborting..."
        );
        return Err(73);
    }
    let start = Instant::now();
    file_pointer_command(id::RESET_FILELIST_READ_PTR, 200).await?;
    for i in 0..index {
        file_pointer_command(id::ADVANCE_FILELIST_READ_PTR, 200).await?;
        if start.elapsed() > FILE_POINTER_TIMEOUT {
            return Err(7);
        }
        if i % 70 == 0 {
            watchdog::pet();
        }
        if get_file_info()?.is_end_of_list() {
            log_message!(
                LogSystem::Adcs,
                LogSeverity::Warning,
                NO_LOG_FILE,
                "End of file list reached at index {}.",
                i
            );
            return Err(6);
        }
    }
    get_file_info()
}

/// Move the file-list pointer to the file with CRC16 `checksum` and return its info.
async fn seek_file_checksum(checksum: u16) -> AdcsResult<FileInfo> {
    let start = Instant::now();
    file_pointer_command(id::RESET_FILELIST_READ_PTR, 200).await?;
    for i in 0..255u16 {
        let info = get_file_info()?;
        if info.is_end_of_list() {
            log_message!(
                LogSystem::Adcs,
                LogSeverity::Warning,
                NO_LOG_FILE,
                "End of file list reached at index {}.",
                i
            );
            return Err(6);
        }
        if info.file_crc16 == checksum {
            return Ok(info);
        }
        file_pointer_command(id::ADVANCE_FILELIST_READ_PTR, 200).await?;
        if start.elapsed() > FILE_POINTER_TIMEOUT {
            return Err(7);
        }
        if i % 70 == 0 {
            watchdog::pet();
        }
    }
    log_message!(
        LogSystem::Adcs,
        LogSeverity::Error,
        NO_LOG_FILE,
        "File index is greater than 255. Aborting..."
    );
    Err(73)
}

/// C: `ADCS_get_sd_card_file_list`: logs one JSON line per file.
pub async fn log_sd_card_file_list(num_to_read: u16, index_offset: u16) -> AdcsResult<()> {
    let start = Instant::now();
    file_pointer_command(id::RESET_FILELIST_READ_PTR, 200).await?;
    for i in 0..index_offset {
        file_pointer_command(id::ADVANCE_FILELIST_READ_PTR, 100).await?;
        if get_file_info()?.is_end_of_list() {
            log_message!(
                LogSystem::Adcs,
                LogSeverity::Warning,
                NO_LOG_FILE,
                "End of file list reached at index {}.",
                i
            );
            return Err(6);
        }
        if start.elapsed() > FILE_POINTER_TIMEOUT {
            return Err(7);
        }
    }
    let mut busy = 0;
    for i in index_offset..index_offset + num_to_read {
        let f = get_file_info()?;
        if f.is_end_of_list() {
            log_message!(
                LogSystem::Adcs,
                LogSeverity::Normal,
                NO_LOG_FILE,
                "End of file list reached."
            );
            break;
        }
        busy += f.busy_updating as u16;
        let (y, mo, d, h, mi, s) = a::msdos_datetime(f.file_date_time_msdos);
        log_message!(
            LogSystem::Adcs,
            LogSeverity::Normal,
            NO_LOG_FILE,
            "{{\"index\":{},\"type\":\"{}\",\"is_busy_updating\":{},\"counter\":{},\"size\":{},\"datetime\":\"{:04}-{:02}-{:02} {:02}:{:02}:{:02}\",\"crc16\":\"0x{:x}\"}}",
            i,
            a::file_type_name(f.file_type),
            f.busy_updating,
            f.file_counter,
            f.file_size,
            y,
            mo,
            d,
            h,
            mi,
            s,
            f.file_crc16
        );
        file_pointer_command(id::ADVANCE_FILELIST_READ_PTR, 100).await?;
    }
    if busy > 0 {
        log_message!(
            LogSystem::Adcs,
            LogSeverity::Warning,
            NO_LOG_FILE,
            "There are {} files currently being updated. Thus, the indexes may shift between now and when you try to copy files from ADCS SD to LittleFS.",
            busy
        );
    }
    Ok(())
}

const BLOCK_LEN: usize = 20480;
const PACKETS_PER_BLOCK: usize = 1024;

/// C: `adcs_download_buffer`.
static DOWNLOAD_BUFFER: crate::shared::Shared<[u8; BLOCK_LEN]> =
    crate::shared::Shared::new([0; BLOCK_LEN]);

fn init_download_burst(ignore_hole_map: bool) -> AdcsResult<()> {
    command(id::INIT_DOWNLOAD_BURST, &[20, ignore_hole_map as u8])
}

/// Read one burst of packets into `DOWNLOAD_BUFFER`, marking them in `hole_map`.
fn read_burst(hole_map: &mut [u16; 64], err_bit: u8) -> AdcsResult<()> {
    DOWNLOAD_BUFFER
        .try_with(|buf| {
            for _ in 0..PACKETS_PER_BLOCK {
                let mut p = [0u8; 22];
                request_telemetry(id::TLM_FILE_DOWNLOAD_BUFFER, &mut p)
                    .map_err(|e| e | (1 << err_bit))?;
                let n = (u16::from_le_bytes([p[0], p[1]]) as usize) % PACKETS_PER_BLOCK;
                buf[n * 20..n * 20 + 20].copy_from_slice(&p[2..]);
                hole_map[n / 16] |= 1 << (n % 16);
            }
            Ok(())
        })
        .unwrap_or(Err(2))
}

/// C: `ADCS_load_sd_file_block_to_filesystem`.
///
/// Error codes keep only the low 8 bits of C's step-flagged codes.
async fn load_block_to_file(info: &FileInfo, block: u32, path: &str) -> AdcsResult<()> {
    let mut load = [0u8; 8];
    load[0] = info.file_type;
    load[1] = info.file_counter;
    load[2..6].copy_from_slice(&(block * BLOCK_LEN as u32).to_le_bytes());
    load[6..8].copy_from_slice(&(PACKETS_PER_BLOCK as u16).to_le_bytes());
    let _ = command(id::LOAD_FILE_DOWNLOAD_BLOCK, &load);
    let (ack, _) = cmd_ack();
    if ack.error_flag != 0 {
        return Err(ack.error_flag | (1 << 3));
    }
    let mut tries = 0;
    loop {
        let ready = tlm(
            id::TLM_DOWNLOAD_BLOCK_READY,
            5,
            DownloadBlockReady::from_bytes,
        )
        .map_err(|e| e | (1 << 4))?;
        if ready.ready {
            break;
        }
        tries += 1;
        if tries > 100 {
            return Err(44);
        }
    }

    let block_start = block as usize * BLOCK_LEN;
    let bytes_in_block = (info.file_size as usize - block_start).min(BLOCK_LEN);
    let required = bytes_in_block.div_ceil(20);
    let mut hole_map = [0u16; 64];

    init_download_burst(true).map_err(|e| e | (1 << 5))?;
    Timer::after_millis(100).await;
    watchdog::pet();
    read_burst(&mut hole_map, 6)?;

    // C intended to re-request missing packets up to 3 times but its condition was inverted
    // (`required < received`); this retries when packets are actually missing.
    let received = |m: &[u16; 64]| {
        (0..required)
            .filter(|&n| m[n / 16] & (1 << (n % 16)) != 0)
            .count()
    };
    let mut attempts = 0;
    while received(&hole_map) < required {
        if attempts >= 3 {
            if info.file_type == a::FILE_TYPE_INDEX {
                break;
            }
            return Err(7);
        }
        attempts += 1;
        for (i, chunk) in hole_map.chunks(8).enumerate() {
            let mut slice = [0u8; 16];
            for (j, w) in chunk.iter().enumerate() {
                slice[j * 2..j * 2 + 2].copy_from_slice(&w.to_le_bytes());
            }
            // Hole maps 1-8 are commands INIT_DOWNLOAD_BURST + 1..8.
            command(id::INIT_DOWNLOAD_BURST + 1 + i as u8, &slice).map_err(|e| e | (1 << 7))?;
        }
        init_download_burst(false)?;
        Timer::after_millis(100).await;
        watchdog::pet();
        read_burst(&mut hole_map, 1)?;
    }

    let r = DOWNLOAD_BUFFER.try_with(|buf| {
        fs::with(|fs| {
            if block == 0 {
                fs.write_file(path, &buf[..bytes_in_block])
            } else {
                fs.append_file(path, &buf[..bytes_in_block])
            }
        })
    });
    match r {
        Some(Ok(())) => Ok(()),
        Some(Err(e)) => {
            log_message!(
                LogSystem::Lfs,
                LogSeverity::Critical,
                NO_LOG_FILE,
                "Error writing to file: {:?}",
                e
            );
            Err(1)
        }
        None => Err(2),
    }
}

/// C: `ADCS_save_sd_file_to_lfs_by_index` / `_by_checksum`: copy an ADCS SD file to `ADCS/...`.
pub async fn save_sd_file_to_lfs(info: FileInfo) -> AdcsResult<()> {
    let start = Instant::now();
    let mut path: heapless::String<24> = heapless::String::new();
    use core::fmt::Write;
    let _ = match info.file_type {
        a::FILE_TYPE_TELEMETRY_LOG => write!(path, "ADCS/log_{:x}.TLM", info.file_crc16),
        a::FILE_TYPE_JPG_IMAGE => write!(path, "ADCS/img_{:x}.jpg", info.file_crc16),
        a::FILE_TYPE_BMP_IMAGE => write!(path, "ADCS/img_{:x}.bmp", info.file_crc16),
        a::FILE_TYPE_INDEX => write!(path, "ADCS/index_file"),
        _ => return Err(1),
    };
    if !fs::is_mounted() {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Warning,
            NO_LOG_FILE,
            "LittleFS not mounted."
        );
        return Err(43);
    }
    let total_blocks = (info.file_size as usize).div_ceil(BLOCK_LEN) as u32;
    for block in 0..total_blocks {
        log_message!(
            LogSystem::Adcs,
            LogSeverity::Normal,
            LogSink::ALL,
            "Loading block {} from ADCS to LittleFS",
            block
        );
        load_block_to_file(&info, block, &path).await?;
        if start.elapsed() > FILE_DOWNLOAD_TIMEOUT {
            return Err(7);
        }
    }
    log_message!(
        LogSystem::Lfs,
        LogSeverity::Normal,
        NO_LOG_FILE,
        "Successfully wrote data to file: {}",
        path.as_str()
    );
    Ok(())
}

pub async fn save_sd_file_to_lfs_by_index(index: u16) -> AdcsResult<()> {
    let info = seek_file_index(index).await?;
    save_sd_file_to_lfs(info).await
}

pub async fn save_sd_file_to_lfs_by_checksum(checksum: u16) -> AdcsResult<()> {
    let info = seek_file_checksum(checksum).await?;
    save_sd_file_to_lfs(info).await
}

fn erase_file(info: &FileInfo) -> AdcsResult<()> {
    command(id::ERASE_FILE, &[info.file_type, info.file_counter, 0])
}

pub async fn erase_sd_file_by_index(index: u16) -> AdcsResult<()> {
    erase_file(&seek_file_index(index).await?)
}

pub async fn erase_sd_file_by_checksum(checksum: u16) -> AdcsResult<()> {
    erase_file(&seek_file_checksum(checksum).await?)
}

/// Start the BMP->JPG conversion of `info` and wait for it; returns the output file counter.
async fn convert_to_jpg(info: &FileInfo, quality_factor: u8, white_balance: u8) -> AdcsResult<u8> {
    if info.file_type != a::FILE_TYPE_BMP_IMAGE {
        log_message!(
            LogSystem::Adcs,
            LogSeverity::Warning,
            NO_LOG_FILE,
            "File (crc16 0x{:x}) is not a BMP image.",
            info.file_crc16
        );
        return Err(7);
    }
    command(
        id::CONVERT_TO_JPG_FILE,
        &[info.file_counter, quality_factor, white_balance],
    )?;
    let mut tries = 0;
    loop {
        let p = tlm(
            id::TLM_JPG_CONVERSION_PROGRESS,
            3,
            ConversionProgress::from_bytes,
        )?;
        if p.conversion_result != a::CONVERSION_RESULT_BUSY
            && p.conversion_result != a::CONVERSION_RESULT_NOT_CONVERTED_YET
        {
            log_message!(
                LogSystem::Adcs,
                LogSeverity::Normal,
                NO_LOG_FILE,
                "JPG conversion complete; output file counter {}",
                p.output_file_counter
            );
            return Ok(p.output_file_counter);
        }
        if tries >= JPG_CONVERT_TIMEOUT_TRIES {
            log_message!(
                LogSystem::Adcs,
                LogSeverity::Normal,
                NO_LOG_FILE,
                "JPG conversion timed out."
            );
            return Err(7);
        }
        tries += 1;
        Timer::after(JPG_CONVERSION_POLLING_INTERVAL).await;
    }
}

pub async fn convert_to_jpg_by_index(
    index: u16,
    quality_factor: u8,
    white_balance: u8,
) -> AdcsResult<u8> {
    convert_to_jpg(
        &seek_file_index(index).await?,
        quality_factor,
        white_balance,
    )
    .await
}

pub async fn convert_to_jpg_by_checksum(
    checksum: u16,
    quality_factor: u8,
    white_balance: u8,
) -> AdcsResult<u8> {
    convert_to_jpg(
        &seek_file_checksum(checksum).await?,
        quality_factor,
        white_balance,
    )
    .await
}
