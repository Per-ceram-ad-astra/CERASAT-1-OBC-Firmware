//! Port of `eps_drivers/eps_time.c`.

use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping::{self, TimeSyncSource};

use super::{EpsError, cmd_correct_time, get_system_status};

/// C: `EPS_set_eps_time_based_on_obc_time()`. Refuses if the OBC time is before 2010.
pub async fn set_eps_time_based_on_obc_time() -> Result<(), EpsError> {
    if timekeeping::get_current_unix_epoch_time_ms() < 1_262_329_200_000 {
        return Err(3);
    }
    let status = get_system_status().await.map_err(|_| 1)?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let delta = ((timekeeping::get_current_unix_epoch_time_ms() + 500) / 1000) as i64
        - i64::from(status.unix_time_sec);
    #[allow(clippy::cast_possible_truncation)]
    let delta = delta as i32;
    let r = cmd_correct_time(delta).await;
    log_message!(
        LogSystem::Eps,
        LogSeverity::Normal,
        LogSink::ALL,
        "EPS time updated by {} seconds.",
        delta
    );
    r.map_err(|_| 2)
}

/// C: `EPS_set_obc_time_based_on_eps_time()`.
pub async fn set_obc_time_based_on_eps_time() -> Result<(), EpsError> {
    let status = get_system_status().await?;
    timekeeping::set_current_unix_epoch_time_ms(
        u64::from(status.unix_time_sec) * 1000,
        TimeSyncSource::EpsRtc,
    );
    Ok(())
}
