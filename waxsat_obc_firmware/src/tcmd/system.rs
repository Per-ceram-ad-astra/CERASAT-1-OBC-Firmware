//! System telecommands. Port of `telecommands/system_telecommand_defs.c`.

use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping;
use waxsat_obc_telecommands::TELECOMMAND_DEFINITIONS;
use waxsat_obc_telecommands::args::system::{AvailableTelecommandsArgs, ExecBlobFromFsArgs};
use serde::Serialize;

use super::{Message, Response, TcmdResult};
use crate::obc::{self, RbfState};
use crate::{executor, fs, state, tcmd_err};

pub fn hello_world() -> TcmdResult<Message<'static>> {
    log_message!(
        LogSystem::Telecommand,
        LogSeverity::Normal,
        LogSink::ALL,
        "Hello, world!"
    );
    Ok(Message {
        message: "Hello, world",
    })
}

#[derive(Serialize)]
pub struct FirmwareVersion {
    pub crate_version: &'static str,
    pub git_hash: &'static str,
    pub optimize: &'static str,
    pub asserts: &'static str,
    pub comment: &'static str,
}

pub fn obc_firmware_version() -> TcmdResult<FirmwareVersion> {
    Ok(FirmwareVersion {
        crate_version: env!("CARGO_PKG_VERSION"),
        git_hash: option_env!("WAXSAT_GIT_HASH").unwrap_or("unknown"),
        optimize: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        asserts: if cfg!(debug_assertions) { "on" } else { "off" },
        comment: "dev",
    })
}

#[derive(Serialize)]
pub struct CoreSystemStats {
    pub timestamp_ms: u64,
    pub uptime_ms: u32,
    pub last_time_resync_ms: u32,
    pub time_synced_ms_ago: u32,
    pub last_time_sync_source: char,
    pub last_tcmd_tssent_ms: u64,
    pub total_tcmd_count: u32,
    pub pending_tcmd_count: usize,
    pub total_beacon_count: u32,
    pub is_lfs_mounted: bool,
    pub reboot_reason: &'static str,
    pub sys_clock_speed_hz: u32,
    pub operation_state: &'static str,
    pub obc_temperature_cC: i32,
    pub mpi_rx_mode: &'static str,
    pub mpi_transceiver_state: &'static str,
    pub mpi_last_reason_for_stopping: &'static str,
    pub gnss_uart_interrupt_enabled: bool,
    pub gnss_rx_mode: &'static str,
    pub eps_total_fault_count: i32,
    pub eps_battery_percent: Option<f32>,
}

pub async fn core_system_stats() -> TcmdResult<CoreSystemStats> {
    let uptime = timekeeping::uptime_ms();
    let (last_tssent, total, pending) = executor::with_agenda(|a| {
        (
            a.latest_received_tcmd_timestamp_sent,
            a.total_tcmd_queued_count,
            a.used_slots_count(),
        )
    });
    let mpi = crate::mpi::status();
    Ok(CoreSystemStats {
        timestamp_ms: timekeeping::get_current_unix_epoch_time_ms(),
        uptime_ms: uptime,
        last_time_resync_ms: timekeeping::uptime_at_last_resync_ms(),
        time_synced_ms_ago: uptime.wrapping_sub(timekeeping::uptime_at_last_resync_ms()),
        last_time_sync_source: timekeeping::last_sync_source().letter(),
        last_tcmd_tssent_ms: last_tssent,
        total_tcmd_count: total,
        pending_tcmd_count: pending,
        total_beacon_count: state::get(&state::COMMS_TOTAL_BEACON_COUNT_SINCE_BOOT),
        is_lfs_mounted: fs::is_mounted(),
        reboot_reason: obc::get_reset_cause().name(),
        sys_clock_speed_hz: obc::sys_clock_hz(),
        operation_state: state::operation_state().name(),
        obc_temperature_cC: obc::temp_get_temperature_cc().await,
        mpi_rx_mode: mpi.rx_mode,
        mpi_transceiver_state: mpi.transceiver_state,
        mpi_last_reason_for_stopping: mpi.last_reason_for_stopping,
        gnss_uart_interrupt_enabled: crate::gnss::is_rx_enabled(),
        gnss_rx_mode: crate::gnss::rx_mode_name(),
        eps_total_fault_count: crate::eps::total_fault_count()
            .await
            .map_or(-1, |c| i32::try_from(c).unwrap_or(i32::MAX)),
        eps_battery_percent: crate::eps::battery_percent().await,
    })
}

pub async fn get_all_system_thermal_info() -> TcmdResult<crate::sys_temp::SystemThermalInfo> {
    crate::sys_temp::get_all_system_thermal_info()
        .await
        .map_err(|e| tcmd_err!(e, "SYS_TEMP_get_raw_thermal_info (err {})", e))
}

/// Max names per page of `available_telecommands`.
const AVAILABLE_TCMDS_PAGE_SIZE: usize = 100;

#[derive(Serialize)]
pub struct AvailableTelecommands {
    pub total: usize,
    pub start: usize,
    pub names: heapless::Vec<&'static str, AVAILABLE_TCMDS_PAGE_SIZE>,
}

pub fn available_telecommands(
    args: &AvailableTelecommandsArgs,
) -> TcmdResult<AvailableTelecommands> {
    let start = usize::from(args.start);
    Ok(AvailableTelecommands {
        total: TELECOMMAND_DEFINITIONS.len(),
        start,
        names: TELECOMMAND_DEFINITIONS
            .iter()
            .skip(start)
            .take(AVAILABLE_TCMDS_PAGE_SIZE)
            .map(|d| d.name)
            .collect(),
    })
}

pub async fn reboot() -> TcmdResult<()> {
    log_message!(
        LogSystem::Obc,
        LogSeverity::Normal,
        LogSink::ALL,
        "Rebooting by telecommand request."
    );
    obc::reboot().await
}

pub fn exec_blob_from_fs(args: &ExecBlobFromFsArgs<'_>, out: &mut Response) -> u8 {
    crate::blob::exec_blob_from_fs(args, out)
}

pub async fn system_self_check(show_passed: bool) -> TcmdResult<crate::self_check::SelfCheckList> {
    Ok(crate::self_check::run(show_passed).await)
}

#[derive(Serialize)]
pub struct RbfStateResponse {
    pub rbf_state: RbfState,
}

pub fn obc_get_rbf_state() -> TcmdResult<RbfStateResponse> {
    Ok(RbfStateResponse {
        rbf_state: obc::get_rbf_state(),
    })
}
