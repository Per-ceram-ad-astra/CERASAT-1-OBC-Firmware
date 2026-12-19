//! The global LittleFS instance, and the lazy log-file sink.
//!
//! Port of `littlefs/littlefs_helper.c` (`LFS_init`) and `log/lazy_file_log_sink.c`.

use waxsat_obc_logic::config;
use waxsat_obc_logic::littlefs::{LfsError, LfsResult, LittleFs, NAND_GEOMETRY};
use waxsat_obc_logic::log::{self, LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping;
use static_cell::StaticCell;

use crate::flash::{self, FlashBlockDevice};
use crate::shared::Shared;

static FS: Shared<&'static mut LittleFs> = Shared::uninit();

/// Wrapper-specific error: the filesystem is in use by an outer call (re-entrancy).
pub const LFS_BUSY: LfsError = LfsError(-1002);

/// Run `f` with the filesystem.
///
/// # Errors
/// `LFS_BUSY` if re-entered, or whatever `f` returns.
pub fn with<R>(f: impl FnOnce(&mut LittleFs) -> LfsResult<R>) -> LfsResult<R> {
    FS.try_with(|fs| f(fs)).unwrap_or(Err(LFS_BUSY))
}

pub fn is_mounted() -> bool {
    FS.try_with(|fs| fs.is_mounted()).unwrap_or(false)
}

/// C: `LFS_init()`. Initializes flash chip 0, mounts, and creates the `logs` directory.
pub fn init() {
    static DEV: StaticCell<FlashBlockDevice> = StaticCell::new();
    static LFS: StaticCell<LittleFs> = StaticCell::new();

    log_message!(
        LogSystem::Lfs,
        LogSeverity::Normal,
        LogSink::all_except(LogSink::FILE),
        "Entering LFS_init()"
    );
    let _ = flash::with(|f| f.init(0));
    let dev: &'static mut FlashBlockDevice = DEV.init(FlashBlockDevice);
    FS.init(LFS.init(LittleFs::new(NAND_GEOMETRY, dev)));
    let _ = mount_logged();
    let _ = with(|fs| fs.make_dir("logs"));
    log_message!(
        LogSystem::Lfs,
        LogSeverity::Normal,
        LogSink::all_except(LogSink::FILE),
        "Completed LFS_init()"
    );
}

/// Mount, logging the outcome (C: `LFS_mount()`).
pub fn mount_logged() -> LfsResult<()> {
    let r = with(LittleFs::mount);
    match r {
        Ok(()) => log_message!(
            LogSystem::Lfs,
            LogSeverity::Normal,
            LogSink::all_except(LogSink::FILE),
            "LittleFS mounting successful!"
        ),
        Err(LfsError::ALREADY_MOUNTED) => {
            log_message!(
                LogSystem::Lfs,
                LogSeverity::Warning,
                LogSink::all_except(LogSink::FILE),
                "LittleFS already mounted!"
            );
        }
        Err(e) => log_message!(
            LogSystem::Lfs,
            LogSeverity::Critical,
            LogSink::all_except(LogSink::FILE),
            "Error: lfs_mount() -> {}",
            e
        ),
    }
    r
}

/// Unmount, after flushing the log buffer (C: `LFS_ensure_unmounted()`).
pub fn ensure_unmounted() -> LfsResult<()> {
    flush_log_buffer();
    with(LittleFs::ensure_unmounted)
}

// ------------------------------------------------------------------- lazy log file sink

/// Log text waiting to be appended to the current log file.
const LOG_BUFFER_SIZE: usize = 8192;
static LOG_BUFFER: Shared<heapless::Vec<u8, LOG_BUFFER_SIZE>> = Shared::new(heapless::Vec::new());

struct LogFileState {
    name: heapless::String<40>,
    timestamp_of_last_sync: u64,
    timestamp_of_last_close: u64,
}

static LOG_FILE: Shared<Option<LogFileState>> = Shared::new(None);

/// Count of log bytes dropped because the buffer was full.
static LOG_BYTES_DROPPED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// The `LOG_SINK_FILE` sink: buffer the message; the background task writes it out.
pub fn log_file_sink(msg: &str) {
    let ok = LOG_BUFFER
        .try_with(|b| b.extend_from_slice(msg.as_bytes()).is_ok())
        .unwrap_or(false);
    if !ok {
        LOG_BYTES_DROPPED.fetch_add(
            u32::try_from(msg.len()).unwrap_or(u32::MAX),
            core::sync::atomic::Ordering::Relaxed,
        );
    }
}

/// Report a failure of the file sink without using it (C: `LOG_log_a_logging_error_if_file_is_broken`).
fn log_a_logging_error(msg: &str) {
    log_message!(
        LogSystem::Log,
        LogSeverity::Error,
        LogSink::all_except(LogSink::FILE),
        "{}",
        msg
    );
}

fn new_log_file_name() -> heapless::String<40> {
    let mut name = heapless::String::new();
    let _ = name.push_str("logs/");
    let _ = name.push_str(&timekeeping::get_current_utc_datetime_str_no_ms());
    let _ = name.push_str(".log");
    name
}

/// Append the buffered log text to the current log file (opening a new one if needed).
pub fn flush_log_buffer() {
    let Some(data) = LOG_BUFFER.try_with(core::mem::take) else {
        return;
    };
    if data.is_empty() {
        return;
    }
    let now = timekeeping::get_current_unix_epoch_time_ms();
    let name = LOG_FILE
        .try_with(|f| {
            f.get_or_insert_with(|| LogFileState {
                name: new_log_file_name(),
                timestamp_of_last_sync: now,
                timestamp_of_last_close: now,
            })
            .name
            .clone()
        })
        .unwrap_or_default();
    let r = with(|fs| {
        fs.ensure_mounted()?;
        fs.append_file(&name, &data)
    });
    let _ = LOG_FILE.try_with(|f| {
        if let Some(f) = f {
            f.timestamp_of_last_sync = now;
        }
    });
    if let Err(e) = r {
        let mut msg: heapless::String<80> = heapless::String::new();
        let _ = core::fmt::write(
            &mut msg,
            format_args!("Log write: append to log file failed: {e}"),
        );
        log_a_logging_error(&msg);
    }
    let dropped = LOG_BYTES_DROPPED.swap(0, core::sync::atomic::Ordering::Relaxed);
    if dropped > 0 {
        log_message!(
            LogSystem::Log,
            LogSeverity::Warning,
            LogSink::ALL,
            "Log file buffer was full; dropped {} bytes of logs.",
            dropped
        );
    }
}

/// C: `LOG_subtask_handle_sync_and_close_of_current_log_file()`. Call periodically.
pub fn log_file_upkeep() {
    let now = timekeeping::get_current_unix_epoch_time_ms();
    let buffered = LOG_BUFFER.try_with(|b| b.len()).unwrap_or(0);
    let (sync_due, rotate_due) = LOG_FILE
        .try_with(|f| match f {
            Some(f) => (
                now.wrapping_sub(f.timestamp_of_last_sync)
                    > u64::from(config::LOG_file_flush_interval_sec.get()) * 1000,
                now.wrapping_sub(f.timestamp_of_last_close)
                    > u64::from(config::LOG_file_rotation_interval_sec.get()) * 1000,
            ),
            None => (true, false),
        })
        .unwrap_or((false, false));

    // Flush periodically, or early if the buffer is getting full.
    if sync_due || buffered > LOG_BUFFER_SIZE * 3 / 4 {
        let start = timekeeping::uptime_ms();
        flush_log_buffer();
        if buffered > 0 {
            log_message!(
                LogSystem::Log,
                LogSeverity::Debug,
                LogSink::all_except(LogSink::FILE),
                "Log file synced in {} ms",
                timekeeping::uptime_ms().wrapping_sub(start)
            );
        }
    }
    if rotate_due {
        flush_log_buffer();
        let _ = LOG_FILE.try_with(|f| *f = None); // The next flush opens a new file.
        log_message!(
            LogSystem::Log,
            LogSeverity::Debug,
            LogSink::all_except(LogSink::FILE),
            "Log file closed (rotated)"
        );
    }
}

/// Is the file sink enabled? (Used to skip work when not logging to files.)
pub fn file_sink_enabled() -> bool {
    log::is_sink_enabled(LogSink::FILE)
}
