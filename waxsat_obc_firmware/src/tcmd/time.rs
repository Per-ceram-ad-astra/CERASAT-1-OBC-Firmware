//! Timekeeping telecommands. Port of `telecommands/timekeeping_telecommand_defs.c`.

use waxsat_obc_logic::timekeeping::{self, TimeSyncSource};
use waxsat_obc_telecommands::args::time::{CorrectSystemTimeArgs, SetSystemTimeArgs};
use serde::Serialize;

use super::{Message, TcmdResult};
use crate::tcmd_err;
use crate::uart::{self, Port};

#[derive(Serialize)]
pub struct SystemTime {
    pub timestamp: heapless::String<30>,
    pub unix_epoch_time_ms: u64,
    pub datetime: heapless::String<32>,
}

pub fn get_system_time() -> TcmdResult<SystemTime> {
    Ok(SystemTime {
        timestamp: timekeeping::get_current_timestamp_str(),
        unix_epoch_time_ms: timekeeping::get_current_unix_epoch_time_ms(),
        datetime: timekeeping::get_current_utc_datetime_str(),
    })
}

/// Accounts for the delay between reception (latest RX on the umbilical or AX100 UART) and execution.
pub fn set_system_time(a: &SetSystemTimeArgs) -> TcmdResult<Message<'static>> {
    let received_at = uart::last_rx_ms(Port::Debug).max(uart::last_rx_ms(Port::Ax100));
    let ms = a.unix_epoch_time_ms + u64::from(timekeeping::uptime_ms().wrapping_sub(received_at));
    timekeeping::set_current_unix_epoch_time_ms(ms, TimeSyncSource::TelecommandAbsolute);
    Ok(Message {
        message: "Updated system time",
    })
}

pub fn set_system_time_approx(a: &SetSystemTimeArgs) -> TcmdResult<Message<'static>> {
    timekeeping::set_current_unix_epoch_time_ms(
        a.unix_epoch_time_ms,
        TimeSyncSource::TelecommandAbsolute,
    );
    Ok(Message {
        message: "Updated system time",
    })
}

pub fn correct_system_time(a: &CorrectSystemTimeArgs) -> TcmdResult<Message<'static>> {
    let now = timekeeping::get_current_unix_epoch_time_ms();
    let new = now
        .checked_add_signed(a.correction_time_ms)
        .ok_or_else(|| tcmd_err!(1, "Correction out of range"))?;
    timekeeping::set_current_unix_epoch_time_ms(new, TimeSyncSource::TelecommandCorrection);
    Ok(Message {
        message: "Updated system time",
    })
}

pub async fn set_obc_time_based_on_eps_time() -> TcmdResult<Message<'static>> {
    crate::eps::time::set_obc_time_based_on_eps_time()
        .await
        .map_err(|_| tcmd_err!(1, "Syncing obc time failed"))?;
    Ok(Message {
        message: "Success syncing obc time",
    })
}

pub async fn set_eps_time_based_on_obc_time() -> TcmdResult<Message<'static>> {
    crate::eps::time::set_eps_time_based_on_obc_time()
        .await
        .map_err(|_| tcmd_err!(1, "Syncing eps time failed."))?;
    Ok(Message {
        message: "Success syncing eps time.",
    })
}

pub async fn set_obc_time_based_on_gnss_time() -> TcmdResult<Message<'static>> {
    crate::gnss::set_obc_time_based_on_gnss_time_uart()
        .await
        .map_err(|e| tcmd_err!(e, "Syncing obc time based on gnss time failed"))?;
    Ok(Message {
        message: "Success syncing obc time based on gnss time",
    })
}

pub async fn set_obc_time_based_on_gnss_pps() -> TcmdResult<Message<'static>> {
    crate::gnss::set_obc_time_based_on_gnss_pps()
        .await
        .map_err(|e| tcmd_err!(e, "Syncing obc time based on gnss pps failed (err {})", e))?;
    Ok(Message {
        message: "Success syncing obc time based on gnss pps",
    })
}
