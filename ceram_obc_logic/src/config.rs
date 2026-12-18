//! Runtime-configurable variables, settable by name via telecommands.
//!
//! Port of `config/configuration.c`. In C, the variables were globals spread across modules and
//! registered here; in Rust they are all defined here and read by the modules that use them.

use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};

use critical_section::Mutex;
use heapless::String;
use serde::Serialize;

/// An integer configuration variable.
pub struct ConfigInt(AtomicU32);

impl ConfigInt {
    #[must_use]
    pub const fn new(v: u32) -> Self {
        Self(AtomicU32::new(v))
    }
    #[must_use]
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }
    pub fn set(&self, v: u32) {
        self.0.store(v, Ordering::Relaxed);
    }
}

/// A string configuration variable with a maximum length of `N` bytes (excluding terminator).
pub struct ConfigStr<const N: usize>(Mutex<RefCell<String<N>>>);

impl<const N: usize> ConfigStr<N> {
    #[must_use]
    pub const fn new() -> Self {
        Self(Mutex::new(RefCell::new(String::new())))
    }
    #[must_use]
    pub fn get(&self) -> String<N> {
        critical_section::with(|cs| self.0.borrow_ref(cs).clone())
    }
    /// Returns `Err(())` if `v` is too long.
    #[allow(clippy::result_unit_err)]
    pub fn set(&self, v: &str) -> Result<(), ()> {
        let s = String::try_from(v).map_err(|_| ())?;
        critical_section::with(|cs| *self.0.borrow_ref_mut(cs) = s);
        Ok(())
    }
}

impl<const N: usize> Default for ConfigStr<N> {
    fn default() -> Self {
        Self::new()
    }
}

macro_rules! int_vars {
    ($( $(#[$doc:meta])* $ident:ident = $default:expr; )*) => {
        $( $(#[$doc])* pub static $ident: ConfigInt = ConfigInt::new($default); )*

        /// Registry of integer config vars, by their (C-compatible) names.
        pub static INT_VARS: &[(&str, &ConfigInt)] = &[ $( (stringify!($ident), &$ident), )* ];
    };
}

int_vars! {
    /// Does nothing. Used for testing configuration variables. Must stay at index 0.
    CONFIG_int_demo_var_1 = 13345;
    CONFIG_EPS_enable_uart_debug_print = 0;
    /// The period of the heartbeat task, in milliseconds. 0 to disable.
    TASK_heartbeat_period_ms = 10990;
    /// The interval at which the EPS overcurrent monitor runs.
    EPS_monitor_interval_ms = 20000;
    EPS_monitor_safety_adcs_interval_ms = 20000;
    EPS_time_sync_period_sec = 600;
    EPS_max_time_deviation_for_sync_ms = 2000;
    /// Reboot after this much uptime (7 days). 0 disables.
    STM32_system_reset_interval_sec = 604_800;
    /// Reboot after this long without an uplink (2.5 days). 0 disables.
    STM32_system_reset_no_uplink_interval_sec = 216_000;
    LOG_file_flush_interval_sec = 60;
    LOG_file_rotation_interval_sec = 1800;
    COMMS_beacon_interval_ms = 20000;
    /// 0=synctime+offset, 1=ISO8601-like with ms, 2=ISO8601-like without ms.
    LOG_timestamp_prefix_format = 0;
    TCMD_enqueue_from_agenda_file_interval_ms = 45000;
    TCMD_enqueue_grace_period_ms = 15000;
    AX100_enable_downlink_uart_logs = 0;
    AX100_enable_downlink_inhibited_uart_logs = 1;
    TCMD_handle_umbilical_tcmds_interval_ms = 400;
    TCMD_handle_ax100_tcmds_interval_ms = 400;
    /// Boolean. Require a valid `sha256` in the telecommand envelope.
    TCMD_require_valid_sha256 = 0;
    /// Boolean. Reject telecommands with a duplicate (or missing) `tssent`.
    TCMD_require_unique_tssent = 0;
    TCMD_max_consecutive_burst_execution_size = 3;
    COMMS_bulk_downlink_delay_per_packet_ms = 208;
    COMMS_uptime_to_start_ant_deployment_sec = 60 * 60;
    COMMS_max_duration_without_uplink_before_setting_default_rf_switch_mode_sec = 15 * 60;
    MPI_max_temperature_shutoff_celcius = 60;
    MPI_max_recording_duration_sec = 900;
    GNSS_write_cmd_mode_data_to_firehose_file = 1;
}

// Aliases with Rust-style names for the most-used ones.
pub use self::CONFIG_EPS_enable_uart_debug_print as EPS_ENABLE_UART_DEBUG_PRINT;
pub use self::LOG_timestamp_prefix_format as LOG_TIMESTAMP_PREFIX_FORMAT;

/// The percentage of a task's stack that should remain free before a warning is logged.
pub const FREERTOS_MIN_REMAINING_STACK_PERCENT: u32 = 20;

pub const COMMS_BEACON_FRIENDLY_MESSAGE_SIZE: usize = 41;
/// Max LittleFS path length (excluding terminator).
pub const LFS_MAX_PATH_LENGTH: usize = 199;

pub static CONFIG_str_demo_var_1: ConfigStr<24> = ConfigStr::new();
pub static CONFIG_str_demo_var_2: ConfigStr<49> = ConfigStr::new();
pub static COMMS_beacon_friendly_message_str: ConfigStr<COMMS_BEACON_FRIENDLY_MESSAGE_SIZE> = ConfigStr::new();
pub static TCMD_active_agenda_filename: ConfigStr<LFS_MAX_PATH_LENGTH> = ConfigStr::new();

pub const DEFAULT_BEACON_FRIENDLY_MESSAGE: &str = "Hello from CERAM-SAT-1";
pub const DEFAULT_ACTIVE_AGENDA_FILENAME: &str = "default_tcmd_agenda.txt";

/// Must be called once at boot, before string config variables are read.
pub fn init_str_defaults() {
    let _ = CONFIG_str_demo_var_1.set("CONFIG_str_demo_var_1");
    let _ = CONFIG_str_demo_var_2.set("CONFIG_str_demo_var_2");
    let _ = COMMS_beacon_friendly_message_str.set(DEFAULT_BEACON_FRIENDLY_MESSAGE);
    let _ = TCMD_active_agenda_filename.set(DEFAULT_ACTIVE_AGENDA_FILENAME);
}

/// Type-erased access to a string config variable.
pub struct StrVar {
    pub name: &'static str,
    pub max_length: usize,
    pub get: fn() -> String<255>,
    pub set: fn(&str) -> Result<(), ()>,
}

macro_rules! str_var {
    ($ident:ident, $n:expr) => {
        StrVar {
            name: stringify!($ident),
            max_length: $n,
            get: || String::try_from($ident.get().as_str()).unwrap_or_default(),
            set: |v| $ident.set(v),
        }
    };
}

pub static STR_VARS: &[StrVar] = &[
    str_var!(CONFIG_str_demo_var_1, 24),
    str_var!(CONFIG_str_demo_var_2, 49),
    str_var!(COMMS_beacon_friendly_message_str, COMMS_BEACON_FRIENDLY_MESSAGE_SIZE),
    str_var!(TCMD_active_agenda_filename, LFS_MAX_PATH_LENGTH),
];

#[must_use]
pub fn find_int_var(name: &str) -> Option<(&'static str, &'static ConfigInt)> {
    INT_VARS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).copied()
}

#[must_use]
pub fn find_str_var(name: &str) -> Option<&'static StrVar> {
    STR_VARS.iter().find(|v| v.name.eq_ignore_ascii_case(name))
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum ConfigSetError {
    ValueTooLarge,
    VariableNotFound,
    StringTooLong,
}

/// C: `CONFIG_set_int_variable()`.
pub fn set_int_variable(name: &str, new_value: u64) -> Result<(), ConfigSetError> {
    let v = u32::try_from(new_value).map_err(|_| ConfigSetError::ValueTooLarge)?;
    let (_, var) = find_int_var(name).ok_or(ConfigSetError::VariableNotFound)?;
    var.set(v);
    Ok(())
}

/// C: `CONFIG_set_str_variable()`.
pub fn set_str_variable(name: &str, new_value: &str) -> Result<(), ConfigSetError> {
    let var = find_str_var(name).ok_or(ConfigSetError::VariableNotFound)?;
    (var.set)(new_value).map_err(|()| ConfigSetError::StringTooLong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_int_vars() {
        assert_eq!(INT_VARS[0].0, "CONFIG_int_demo_var_1");
        assert!(set_int_variable("config_int_demo_var_1", 42).is_ok());
        assert_eq!(CONFIG_int_demo_var_1.get(), 42);
        assert_eq!(set_int_variable("CONFIG_int_demo_var_1", u64::from(u32::MAX) + 1), Err(ConfigSetError::ValueTooLarge));
        assert_eq!(set_int_variable("nope", 1), Err(ConfigSetError::VariableNotFound));
        set_int_variable("CONFIG_int_demo_var_1", 13345).unwrap();
    }

    #[test]
    fn test_str_vars() {
        init_str_defaults();
        assert_eq!((STR_VARS[0].get)().as_str(), "CONFIG_str_demo_var_1");
        assert!(set_str_variable("CONFIG_str_demo_var_1", "short").is_ok());
        assert_eq!(CONFIG_str_demo_var_1.get().as_str(), "short");
        assert_eq!(
            set_str_variable("CONFIG_str_demo_var_1", "this string is way too long for 24"),
            Err(ConfigSetError::StringTooLong)
        );
    }
}
