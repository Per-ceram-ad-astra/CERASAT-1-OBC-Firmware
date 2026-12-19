//! Logging system: `log_message!` formats a message, keeps it in an in-memory table, and sends
//! it to each enabled sink (umbilical UART, UHF radio, file).
//!
//! Port of `log/log.c`. The sinks themselves are hardware-specific and are registered by the
//! firmware with [`set_sink_handlers`].

use core::cell::{Cell, RefCell};
use core::fmt::{self, Write as _};
use core::sync::atomic::{AtomicU8, Ordering};

use critical_section::Mutex;
use heapless::String;
use serde::Serialize;

use crate::config;
use crate::timekeeping;

/// Max length of the formatted (user part of the) message. Restricted by radio packet length.
pub const LOG_FORMATTED_MESSAGE_MAX_LENGTH: usize = 185;
const LOG_TIMESTAMP_MAX_LENGTH: usize = 30;
/// Includes prefix, with cushion for delimiters, newline.
pub const LOG_FULL_MESSAGE_MAX_LENGTH: usize = LOG_FORMATTED_MESSAGE_MAX_LENGTH + LOG_TIMESTAMP_MAX_LENGTH + 6 + 6 + 1;
pub const LOG_MEMORY_NUMBER_OF_ENTRIES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(u32)]
pub enum LogSeverity {
    Debug = 1 << 0,
    Normal = 1 << 1,
    Warning = 1 << 2,
    Error = 1 << 3,
    Critical = 1 << 4,
}

impl LogSeverity {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Normal => "INFO",
            Self::Warning => "WARN",
            Self::Error => "ERR",
            Self::Critical => "CRIT",
        }
    }
    #[must_use]
    pub const fn mask(self) -> u32 {
        self as u32
    }
}

/// Bitmask of log sinks (destinations).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogSink(pub u32);

impl LogSink {
    pub const NONE: Self = Self(0);
    pub const UHF_RADIO: Self = Self(1 << 0);
    /// The lazy file sink.
    pub const FILE: Self = Self(1 << 1);
    pub const UMBILICAL_UART: Self = Self(1 << 2);
    pub const UNKNOWN: Self = Self(1 << 3);
    /// SEGGER RTT, read by a debug probe. Not in the C firmware; output is dropped when no probe is attached.
    pub const RTT: Self = Self(1 << 4);
    pub const ALL: Self = Self((1 << 5) - 1);

    /// All sinks except those in `exceptions` (C: `LOG_all_sinks_except()`).
    #[must_use]
    pub const fn all_except(exceptions: Self) -> Self {
        Self(Self::ALL.0 & !exceptions.0)
    }
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl core::ops::BitOr for LogSink {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(u32)]
pub enum LogSystem {
    Obc = 1 << 0,
    UhfRadio = 1 << 1,
    UmbilicalUart = 1 << 2,
    Gnss = 1 << 3,
    Mpi = 1 << 4,
    Eps = 1 << 5,
    Boom = 1 << 6,
    Adcs = 1 << 7,
    Lfs = 1 << 8,
    Flash = 1 << 9,
    AntennaDeploy = 1 << 10,
    Log = 1 << 11,
    Telecommand = 1 << 12,
    UnitTest = 1 << 13,
    Unknown = 1 << 14,
}

pub const LOG_SYSTEM_ALL_MASK: u32 = (1 << 15) - 1;

/// The reason the log call was executed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LogContext {
    /// 'A': logs that originate in background tasks.
    Autonomous = 0,
    /// 'T'
    ImmediateTelecommand = 1,
    /// 'S'
    ScheduledTelecommand = 2,
}

static CURRENT_LOG_CONTEXT: AtomicU8 = AtomicU8::new(LogContext::Autonomous as u8);

pub fn set_current_log_context(ctx: LogContext) {
    CURRENT_LOG_CONTEXT.store(ctx as u8, Ordering::Relaxed);
}

fn current_log_context_char() -> char {
    match CURRENT_LOG_CONTEXT.load(Ordering::Relaxed) {
        0 => 'A',
        1 => 'T',
        2 => 'S',
        _ => '?',
    }
}

const SEVERITY_MASK_ALL: u32 = 0xFF;
const SEVERITY_MASK_ALL_EXCEPT_DEBUG: u32 = SEVERITY_MASK_ALL & !(LogSeverity::Debug as u32);

#[derive(Clone, Copy, Debug, Serialize)]
pub struct SinkConfig {
    #[serde(skip)]
    pub sink: LogSink,
    pub name: &'static str,
    pub enabled: bool,
    pub severity_mask: u32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct SystemConfig {
    #[serde(skip)]
    pub system: LogSystem,
    pub name: &'static str,
    pub log_file_path: &'static str,
    pub file_logging_enabled: bool,
    pub severity_mask: u32,
}

pub const NUMBER_OF_SINKS: usize = 4;
pub const NUMBER_OF_SYSTEMS: usize = 15;

const DEFAULT_SINKS: [SinkConfig; NUMBER_OF_SINKS] = [
    SinkConfig { sink: LogSink::UHF_RADIO, name: "UHF_RADIO", enabled: false, severity_mask: SEVERITY_MASK_ALL_EXCEPT_DEBUG },
    SinkConfig { sink: LogSink::FILE, name: "FILE", enabled: false, severity_mask: SEVERITY_MASK_ALL_EXCEPT_DEBUG },
    SinkConfig { sink: LogSink::UMBILICAL_UART, name: "UMBILICAL", enabled: true, severity_mask: SEVERITY_MASK_ALL_EXCEPT_DEBUG },
    SinkConfig { sink: LogSink::RTT, name: "RTT", enabled: true, severity_mask: SEVERITY_MASK_ALL_EXCEPT_DEBUG },
];

macro_rules! sys {
    ($sys:ident, $name:literal, $path:literal) => {
        SystemConfig {
            system: LogSystem::$sys,
            name: $name,
            log_file_path: $path,
            file_logging_enabled: true,
            severity_mask: SEVERITY_MASK_ALL,
        }
    };
}

// Order must match the `LogSystem` bit positions. The log file names here are unused (all logs go
// to the lazy rotating log file), as in the C implementation.
const DEFAULT_SYSTEMS: [SystemConfig; NUMBER_OF_SYSTEMS] = [
    sys!(Obc, "OBC", "/logs/obc_system.log"),
    sys!(UhfRadio, "RADIO", "/logs/uhf_radio_system.log"),
    sys!(UmbilicalUart, "UART", "/logs/umbilical_uart_system.log"),
    sys!(Gnss, "GNSS", "/logs/gnss_system.log"),
    sys!(Mpi, "MPI", "/logs/mpi_system.log"),
    sys!(Eps, "EPS", "/logs/eps_system.log"),
    sys!(Boom, "BOOM", "/logs/boom_system.log"),
    sys!(Adcs, "ADCS", "/logs/adcs_system.log"),
    sys!(Lfs, "LFS", "/logs/lfs_system.log"),
    sys!(Flash, "FLASH", "/logs/flash_system.log"),
    sys!(AntennaDeploy, "ANTS", "/logs/antenna_deploy_system.log"),
    sys!(Log, "LOG", "/logs/log_system.log"),
    sys!(Telecommand, "TCMD", "/logs/telecommand_system.log"),
    sys!(UnitTest, "TEST", "/logs/unit_test_system.log"),
    sys!(Unknown, "UNK", "/logs/unknown_system.log"),
];

pub type FullLogMessage = String<LOG_FULL_MESSAGE_MAX_LENGTH>;

struct LogState {
    sinks: [SinkConfig; NUMBER_OF_SINKS],
    systems: [SystemConfig; NUMBER_OF_SYSTEMS],
    memory_table: [FullLogMessage; LOG_MEMORY_NUMBER_OF_ENTRIES],
    /// Index of the most recent entry. Starts at the last slot so the first log rolls to 0.
    memory_index: usize,
}

static STATE: Mutex<RefCell<LogState>> = Mutex::new(RefCell::new(LogState {
    sinks: DEFAULT_SINKS,
    systems: DEFAULT_SYSTEMS,
    memory_table: [const { String::new() }; LOG_MEMORY_NUMBER_OF_ENTRIES],
    memory_index: LOG_MEMORY_NUMBER_OF_ENTRIES - 1,
}));

/// Hardware-specific sink implementations, registered by the firmware.
#[derive(Clone, Copy)]
pub struct SinkHandlers {
    pub umbilical_uart: fn(&str),
    pub uhf_radio: fn(&str),
    pub file: fn(&str),
    pub rtt: fn(&str),
}

fn noop_sink(_: &str) {}

static HANDLERS: Mutex<Cell<SinkHandlers>> = Mutex::new(Cell::new(SinkHandlers {
    umbilical_uart: noop_sink,
    uhf_radio: noop_sink,
    file: noop_sink,
    rtt: noop_sink,
}));

pub fn set_sink_handlers(handlers: SinkHandlers) {
    critical_section::with(|cs| HANDLERS.borrow(cs).set(handlers));
}

#[must_use]
pub fn sink_handlers() -> SinkHandlers {
    critical_section::with(|cs| HANDLERS.borrow(cs).get())
}

/// A `fmt::Write` into a heapless string that truncates (like `vsnprintf`) instead of failing.
pub struct TruncatingWriter<'a, const N: usize>(pub &'a mut String<N>);

impl<const N: usize> fmt::Write for TruncatingWriter<'_, N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            if self.0.push(c).is_err() {
                break;
            }
        }
        Ok(())
    }
}

/// Use [`log_message!`] instead of calling this directly.
pub fn log_message_fmt(system: LogSystem, severity: LogSeverity, sink_mask: LogSink, args: fmt::Arguments<'_>) {
    let system_idx = (system as u32).trailing_zeros() as usize;

    let timestamp: String<32> = match config::LOG_TIMESTAMP_PREFIX_FORMAT.get() {
        1 => timekeeping::get_current_utc_datetime_str(),
        2 => timekeeping::get_current_utc_datetime_str_no_ms(),
        _ => {
            let mut s = String::new();
            let _ = s.push_str(&timekeeping::get_current_timestamp_str());
            s
        }
    };

    let mut msg: String<LOG_FORMATTED_MESSAGE_MAX_LENGTH> = String::new();
    let _ = TruncatingWriter(&mut msg).write_fmt(args);

    // Prepare the message and figure out which sinks get it, inside the lock; send it outside.
    let mut full = FullLogMessage::new();
    let mut send_to = [false; NUMBER_OF_SINKS];
    let proceed = critical_section::with(|cs| {
        let mut st = STATE.borrow_ref_mut(cs);
        let sys = st.systems[system_idx];

        // Quick return for debug messages when debugging is disabled.
        if severity == LogSeverity::Debug {
            if sys.severity_mask & severity.mask() == 0 {
                return false;
            }
            if !st.sinks.iter().any(|s| s.enabled && s.severity_mask & severity.mask() != 0) {
                return false;
            }
        }

        let _ = write!(
            TruncatingWriter(&mut full),
            "{} [{}:{}:{}]: {}\n",
            timestamp,
            current_log_context_char(),
            sys.name,
            severity.name(),
            msg
        );
        st.memory_index = (st.memory_index + 1) % LOG_MEMORY_NUMBER_OF_ENTRIES;
        let idx = st.memory_index;
        st.memory_table[idx].clone_from(&full);

        for (i, sink) in st.sinks.iter().enumerate() {
            send_to[i] = sink.enabled
                && sink_mask.contains(sink.sink)
                && (severity.mask() & sink.severity_mask) != 0
                && (severity.mask() & sys.severity_mask) != 0
                && (sink.sink != LogSink::FILE || sys.file_logging_enabled);
        }
        true
    });
    if !proceed {
        return;
    }

    let handlers = sink_handlers();
    if send_to[0] {
        (handlers.uhf_radio)(&full);
    }
    if send_to[1] {
        (handlers.file)(&full);
    }
    if send_to[2] {
        (handlers.umbilical_uart)(&full);
    }
    if send_to[3] {
        (handlers.rtt)(&full);
    }
}

/// Log a message to several destinations (sinks).
///
/// `log_message!(LogSystem::Lfs, LogSeverity::Normal, LogSink::ALL, "Opened {}", name);`
#[macro_export]
macro_rules! log_message {
    ($system:expr, $severity:expr, $sinks:expr, $($arg:tt)*) => {
        $crate::log::log_message_fmt($system, $severity, $sinks, format_args!($($arg)*))
    };
}

fn with_state<R>(f: impl FnOnce(&mut LogState) -> R) -> R {
    critical_section::with(|cs| f(&mut STATE.borrow_ref_mut(cs)))
}

/// Parse a sink name, as used by telecommands (e.g. "UHF_RADIO", "FILE", "UMBILICAL").
#[must_use]
pub fn sink_from_name(name: &str) -> Option<LogSink> {
    DEFAULT_SINKS.iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.sink)
}

/// Parse a system name, as used by telecommands (e.g. "OBC", "EPS").
#[must_use]
pub fn system_from_name(name: &str) -> Option<LogSystem> {
    DEFAULT_SYSTEMS.iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.system)
}

#[must_use]
pub fn is_sink_enabled(sink: LogSink) -> bool {
    with_state(|st| st.sinks.iter().any(|s| s.sink == sink && s.enabled))
}

pub fn set_sink_enabled_state(sink: LogSink, enabled: bool) {
    let name = with_state(|st| {
        st.sinks.iter_mut().find(|s| s.sink == sink).map(|s| {
            s.enabled = enabled;
            s.name
        })
    });
    if let Some(name) = name {
        crate::log_message!(
            LogSystem::Log,
            LogSeverity::Normal,
            LogSink::ALL,
            "{} logging to {}",
            if enabled { "Enabled" } else { "Disabled" },
            name
        );
    }
}

pub fn set_sink_debugging_messages_enabled_state(sink: LogSink, enabled: bool) {
    let name = with_state(|st| {
        st.sinks.iter_mut().find(|s| s.sink == sink).map(|s| {
            if enabled {
                s.severity_mask |= LogSeverity::Debug.mask();
            } else {
                s.severity_mask &= !LogSeverity::Debug.mask();
            }
            s.name
        })
    });
    if let Some(name) = name {
        crate::log_message!(
            LogSystem::Log,
            LogSeverity::Normal,
            LogSink::ALL,
            "{} debugging on the {} sink",
            if enabled { "Enabled" } else { "Disabled" },
            name
        );
    }
}

fn system_idx(system: LogSystem) -> usize {
    (system as u32).trailing_zeros() as usize
}

pub fn set_system_debugging_messages_enabled_state(system: LogSystem, enabled: bool) {
    let name = with_state(|st| {
        let s = &mut st.systems[system_idx(system)];
        if enabled {
            s.severity_mask |= LogSeverity::Debug.mask();
        } else {
            s.severity_mask &= !LogSeverity::Debug.mask();
        }
        s.name
    });
    crate::log_message!(
        LogSystem::Log,
        LogSeverity::Normal,
        LogSink::ALL,
        "{} debugging for the {} system",
        if enabled { "Enabled" } else { "Disabled" },
        name
    );
}

pub fn set_system_severity_mask(system: LogSystem, severity_mask: u32) {
    with_state(|st| st.systems[system_idx(system)].severity_mask = severity_mask);
    crate::log_message!(LogSystem::Log, LogSeverity::Normal, LogSink::ALL, "LOG_set_system_severity_mask(): updated severity");
}

pub fn set_system_file_logging_enabled_state(system: LogSystem, enabled: bool) {
    let name = with_state(|st| {
        let s = &mut st.systems[system_idx(system)];
        s.file_logging_enabled = enabled;
        s.name
    });
    crate::log_message!(
        LogSystem::Log,
        LogSeverity::Normal,
        LogSink::ALL,
        "{} file logging for {}",
        if enabled { "Enabled" } else { "Disabled" },
        name
    );
}

#[must_use]
pub fn is_system_file_logging_enabled(system: LogSystem) -> bool {
    with_state(|st| st.systems[system_idx(system)].file_logging_enabled)
}

#[must_use]
pub fn sink_configs() -> [SinkConfig; NUMBER_OF_SINKS] {
    with_state(|st| st.sinks)
}

#[must_use]
pub fn system_configs() -> [SystemConfig; NUMBER_OF_SYSTEMS] {
    with_state(|st| st.systems)
}

/// Index of the most recent in-memory log message.
#[must_use]
pub fn memory_table_index_of_most_recent_entry() -> usize {
    with_state(|st| st.memory_index)
}

/// Copy of the in-memory log message at `index` (empty if never written).
#[must_use]
pub fn memory_table_message_at(index: usize) -> FullLogMessage {
    with_state(|st| st.memory_table[index % LOG_MEMORY_NUMBER_OF_ENTRIES].clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    static CAPTURED: StdMutex<std::vec::Vec<std::string::String>> = StdMutex::new(std::vec::Vec::new());
    fn capture(s: &str) {
        CAPTURED.lock().unwrap().push(s.into());
    }

    #[test]
    fn test_log_message_format_and_memory_table() {
        set_sink_handlers(SinkHandlers { umbilical_uart: capture, uhf_radio: noop_sink, file: noop_sink, rtt: noop_sink });
        crate::log_message!(LogSystem::Telecommand, LogSeverity::Normal, LogSink::ALL, "Hello, {}!", "world");
        let idx = memory_table_index_of_most_recent_entry();
        let msg = memory_table_message_at(idx);
        assert!(msg.ends_with(" [A:TCMD:INFO]: Hello, world!\n"), "{msg}");
        assert!(CAPTURED.lock().unwrap().iter().any(|m| m.contains("Hello, world!")));

        // Debug messages are filtered by default (sink masks exclude debug).
        crate::log_message!(LogSystem::Telecommand, LogSeverity::Debug, LogSink::ALL, "secret debug");
        assert!(!CAPTURED.lock().unwrap().iter().any(|m| m.contains("secret debug")));
    }

    #[test]
    fn test_truncation() {
        let mut s: String<5> = String::new();
        let _ = write!(TruncatingWriter(&mut s), "{}", "abcdefgh");
        assert_eq!(s.as_str(), "abcde");
    }

    #[test]
    fn test_sink_masks() {
        assert_eq!(LogSink::all_except(LogSink::FILE).0, 0b1_1101);
        assert_eq!(sink_from_name("umbilical"), Some(LogSink::UMBILICAL_UART));
        assert_eq!(sink_from_name("rtt"), Some(LogSink::RTT));
        assert_eq!(system_from_name("EPS"), Some(LogSystem::Eps));
    }
}
