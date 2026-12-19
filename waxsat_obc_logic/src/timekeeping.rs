//! System timekeeping: unix time is derived from the uptime counter plus the last sync point.
//!
//! Port of `timekeeping/timekeeping.c`.

use core::cell::Cell;
use core::fmt::Write as _;

use critical_section::Mutex;
use heapless::String;

use crate::log::{LogSeverity, LogSink, LogSystem};
use crate::log_message;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum TimeSyncSource {
    None,
    GnssUart,
    GnssPps,
    TelecommandAbsolute,
    TelecommandCorrection,
    /// Electrical Power System's Real-Time Clock (precise to 1 second only).
    EpsRtc,
}

impl TimeSyncSource {
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            Self::GnssUart => 'G',
            Self::GnssPps => 'P',
            Self::TelecommandAbsolute => 'T',
            Self::TelecommandCorrection => 'C',
            Self::EpsRtc => 'E',
            Self::None => 'N',
        }
    }
}

#[derive(Clone, Copy)]
struct SyncState {
    unix_epoch_time_at_last_resync_ms: u64,
    uptime_at_last_resync_ms: u32,
    source: TimeSyncSource,
}

static SYNC: Mutex<Cell<SyncState>> = Mutex::new(Cell::new(SyncState {
    unix_epoch_time_at_last_resync_ms: 0,
    uptime_at_last_resync_ms: 0,
    source: TimeSyncSource::None,
}));

fn default_uptime() -> u32 {
    0
}
static UPTIME_SOURCE: Mutex<Cell<fn() -> u32>> = Mutex::new(Cell::new(default_uptime));

/// Register the hardware uptime counter (ms). Called once by the firmware at boot.
pub fn set_uptime_source(f: fn() -> u32) {
    critical_section::with(|cs| UPTIME_SOURCE.borrow(cs).set(f));
}

/// System uptime in milliseconds (wraps after ~49 days, like the C `TIME_uptime_ms()`).
#[must_use]
pub fn uptime_ms() -> u32 {
    let f = critical_section::with(|cs| UPTIME_SOURCE.borrow(cs).get());
    f()
}

fn sync_state() -> SyncState {
    critical_section::with(|cs| SYNC.borrow(cs).get())
}

#[must_use]
pub fn last_sync_source() -> TimeSyncSource {
    sync_state().source
}
#[must_use]
pub fn unix_epoch_time_at_last_resync_ms() -> u64 {
    sync_state().unix_epoch_time_at_last_resync_ms
}
#[must_use]
pub fn uptime_at_last_resync_ms() -> u32 {
    sync_state().uptime_at_last_resync_ms
}

/// Convert an uptime value into unix epoch time, using the latest sync point.
#[must_use]
pub fn convert_uptime_to_unix_epoch_time_ms(uptime_ms: u32) -> u64 {
    let s = sync_state();
    u64::from(uptime_ms.wrapping_sub(s.uptime_at_last_resync_ms))
        .wrapping_add(s.unix_epoch_time_at_last_resync_ms)
}

#[must_use]
pub fn get_current_unix_epoch_time_ms() -> u64 {
    convert_uptime_to_unix_epoch_time_ms(uptime_ms())
}

/// Use upon receiving a time update (telecommand, GNSS, EPS).
pub fn set_current_unix_epoch_time_ms(current_unix_epoch_time_ms: u64, source: TimeSyncSource) {
    let before = sync_state();
    let is_before_last_sync = current_unix_epoch_time_ms < before.unix_epoch_time_at_last_resync_ms;
    let time_before_sync_ms = get_current_unix_epoch_time_ms();
    #[allow(clippy::cast_possible_wrap)]
    let correction_ms = current_unix_epoch_time_ms.wrapping_sub(time_before_sync_ms) as i64;
    let old_time_str = get_current_utc_datetime_str();

    let now_uptime = uptime_ms();
    critical_section::with(|cs| {
        SYNC.borrow(cs).set(SyncState {
            unix_epoch_time_at_last_resync_ms: current_unix_epoch_time_ms,
            uptime_at_last_resync_ms: now_uptime,
            source,
        });
    });

    if is_before_last_sync {
        log_message!(
            LogSystem::Obc,
            LogSeverity::Warning,
            LogSink::ALL,
            "TIME_set_current_unix_epoch_time_ms: current time is before the last sync (last_resync={:013})",
            current_unix_epoch_time_ms
        );
    }
    if !(-1999..=1999).contains(&correction_ms) {
        log_message!(
            LogSystem::Obc,
            LogSeverity::Warning,
            LogSink::ALL,
            "Synchronization has changed system time by 2000ms or more. Time deviation was {} ms.",
            correction_ms
        );
    }
    let new_time_str = get_current_utc_datetime_str();
    log_message!(
        LogSystem::Obc,
        LogSeverity::Normal,
        LogSink::ALL,
        "Time synchronized. Old time: {}, New time: {}, Clock shift: {} ms.",
        old_time_str,
        new_time_str,
        correction_ms
    );
}

/// "sync time + offset + source" format, e.g. `1719169299720+0000042000_N`.
#[must_use]
pub fn format_timestamp_str(uptime_ms: u32, sync_source: TimeSyncSource) -> String<30> {
    let s = sync_state();
    let mut out = String::new();
    let _ = write!(
        out,
        "{:013}+{:010}_{}",
        s.unix_epoch_time_at_last_resync_ms,
        uptime_ms.wrapping_sub(s.uptime_at_last_resync_ms),
        sync_source.letter()
    );
    out
}

#[must_use]
pub fn get_current_timestamp_str() -> String<30> {
    format_timestamp_str(uptime_ms(), last_sync_source())
}

/// Broken-down UTC time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UtcDateTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Equivalent of `gmtime()`, via Howard Hinnant's civil-from-days algorithm.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)]
pub const fn unix_seconds_to_utc(seconds: u64) -> UtcDateTime {
    let days = (seconds / 86400) as i64;
    let secs_of_day = (seconds % 86400) as u32;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    UtcDateTime {
        year: if m <= 2 { y + 1 } else { y },
        month: m,
        day: d,
        hour: secs_of_day / 3600,
        minute: (secs_of_day / 60) % 60,
        second: secs_of_day % 60,
    }
}

/// Inverse of [`unix_seconds_to_utc`] (days-from-civil). Used by GNSS/EPS time conversion.
#[must_use]
#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
pub const fn utc_to_unix_seconds(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> u64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    (days * 86400 + (hour as i64) * 3600 + (minute as i64) * 60 + second as i64) as u64
}

/// e.g. `2024-06-23T180132.142Z_T`
#[must_use]
pub fn format_utc_datetime_str(timestamp_ms: u64, sync_source: TimeSyncSource) -> String<32> {
    let t = unix_seconds_to_utc(timestamp_ms / 1000);
    let mut out = String::new();
    let _ = write!(
        out,
        "{}-{:02}-{:02}T{:02}{:02}{:02}.{:03}Z_{}",
        t.year,
        t.month,
        t.day,
        t.hour,
        t.minute,
        t.second,
        timestamp_ms % 1000,
        sync_source.letter()
    );
    out
}

/// e.g. `2024-06-23T180132Z` (used for log file names).
#[must_use]
pub fn format_utc_datetime_str_no_ms(timestamp_ms: u64) -> String<32> {
    let t = unix_seconds_to_utc(timestamp_ms / 1000);
    let mut out = String::new();
    let _ = write!(
        out,
        "{}-{:02}-{:02}T{:02}{:02}{:02}Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    );
    out
}

#[must_use]
pub fn get_current_utc_datetime_str() -> String<32> {
    format_utc_datetime_str(get_current_unix_epoch_time_ms(), last_sync_source())
}

#[must_use]
pub fn get_current_utc_datetime_str_no_ms() -> String<32> {
    format_utc_datetime_str_no_ms(get_current_unix_epoch_time_ms())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_utc_conversion() {
        assert_eq!(
            unix_seconds_to_utc(0),
            UtcDateTime { year: 1970, month: 1, day: 1, hour: 0, minute: 0, second: 0 }
        );
        // 2024-06-23T18:01:32Z
        let t = unix_seconds_to_utc(1_719_165_692);
        assert_eq!((t.year, t.month, t.day, t.hour, t.minute, t.second), (2024, 6, 23, 18, 1, 32));
        // Leap day.
        let t = unix_seconds_to_utc(1_709_164_800);
        assert_eq!((t.year, t.month, t.day), (2024, 2, 29));
        assert_eq!(utc_to_unix_seconds(2024, 6, 23, 18, 1, 32), 1_719_165_692);
        assert_eq!(utc_to_unix_seconds(2024, 2, 29, 0, 0, 0), 1_709_164_800);
    }

    #[test]
    fn test_format_strings() {
        assert_eq!(
            format_utc_datetime_str(1_719_165_692_142, TimeSyncSource::TelecommandAbsolute).as_str(),
            "2024-06-23T180132.142Z_T"
        );
        assert_eq!(format_utc_datetime_str_no_ms(1_719_165_692_142).as_str(), "2024-06-23T180132Z");
        assert_eq!(format_timestamp_str(42000, TimeSyncSource::None).as_str(), "0000000000000+0000042000_N");
    }
}
