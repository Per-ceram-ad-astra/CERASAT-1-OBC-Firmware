//! EPS telecommands. Port of `telecommands/eps_telecommands.c`.

use core::sync::atomic::Ordering;

use waxsat_obc_logic::eps::{self as types, EpsChannel, PduActiveChannels, SingleChannelData};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_telecommands::args::eps::*;
use serde::Serialize;

use super::{OwnedMessage, Response, TcmdResult, respond};
use crate::eps;
use crate::tcmd_err;

fn simple(name: &str, r: Result<(), u8>) -> TcmdResult<OwnedMessage> {
    r.map_err(|e| tcmd_err!(1, "{}() failed (err {})", name, e))?;
    Ok(OwnedMessage::new(format_args!("{}() successful.", name)))
}

pub async fn eps_watchdog() -> TcmdResult<OwnedMessage> {
    simple("EPS_CMD_watchdog", eps::cmd_watchdog().await)
}
pub async fn eps_system_reset() -> TcmdResult<OwnedMessage> {
    simple("EPS_CMD_system_reset", eps::cmd_system_reset().await)
}
pub async fn eps_no_operation() -> TcmdResult<OwnedMessage> {
    simple("EPS_CMD_no_operation", eps::cmd_no_operation().await)
}
pub async fn eps_cancel_operation() -> TcmdResult<OwnedMessage> {
    simple(
        "EPS_CMD_cancel_operation",
        eps::cmd_cancel_operation().await,
    )
}

pub async fn eps_switch_to_mode(a: &EpsSwitchToModeArgs<'_>) -> TcmdResult<OwnedMessage> {
    let r = if a.mode.eq_ignore_ascii_case("nominal") {
        eps::cmd_switch_to_nominal_mode().await
    } else if a.mode.eq_ignore_ascii_case("safety") {
        eps::cmd_switch_to_safety_mode().await
    } else {
        return Err(tcmd_err!(1, "Invalid mode: {}", a.mode));
    };
    r.map_err(|e| tcmd_err!(1, "EPS_CMD_switch_to_{}_mode() failed (err {})", a.mode, e))?;
    Ok(OwnedMessage::new(format_args!(
        "EPS_CMD_switch_to_{}_mode() successful.",
        a.mode
    )))
}

fn parse_channel(s: &str) -> TcmdResult<EpsChannel> {
    EpsChannel::from_str(s).ok_or_else(|| tcmd_err!(4, "Unknown channel: {}", s))
}

pub async fn eps_set_channel_enabled(a: &EpsSetChannelEnabledArgs<'_>) -> TcmdResult<OwnedMessage> {
    let ch = parse_channel(a.channel)?;
    let verb = if a.enabled { "enable" } else { "disable" };
    if !a.enabled
        && matches!(
            ch,
            EpsChannel::Stack3v3 | EpsChannel::Stack5v | EpsChannel::VbattStack
        )
    {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Warning,
            LogSink::ALL,
            "Cannot disable the stack channels: {}.",
            ch.name()
        );
        return Err(tcmd_err!(
            8,
            "Cannot disable the stack channels: {}",
            ch.name()
        ));
    }
    eps::set_channel_enabled(ch, a.enabled).await.map_err(|e| {
        tcmd_err!(
            5,
            "EPS {} channel {} ({}) failed (err {}).",
            verb,
            ch as u8,
            ch.name(),
            e
        )
    })?;
    Ok(OwnedMessage::new(format_args!(
        "EPS {} channel {} ({}) executed.",
        verb,
        ch as u8,
        ch.name()
    )))
}

/// Query, then serialize into `out` (the housekeeping structs are large; avoid an extra copy).
async fn query_json<T: Serialize>(
    out: &mut Response,
    name: &str,
    f: impl Future<Output = Result<T, u8>>,
) -> u8 {
    respond(
        out,
        f.await.map_err(|e| tcmd_err!(1, "{} (err {})", name, e)),
    )
}

pub async fn eps_get_system_status_json(out: &mut Response) -> u8 {
    query_json(out, "EPS_CMD_get_system_status", eps::get_system_status()).await
}
pub async fn eps_get_pdu_overcurrent_fault_state_json(out: &mut Response) -> u8 {
    query_json(
        out,
        "EPS_CMD_get_pdu_overcurrent_fault_state",
        eps::get_pdu_overcurrent_fault_state(),
    )
    .await
}
pub async fn eps_get_pbu_abf_placed_state_json(out: &mut Response) -> u8 {
    query_json(
        out,
        "EPS_CMD_get_pbu_abf_placed_state",
        eps::get_pbu_abf_placed_state(),
    )
    .await
}
pub async fn eps_get_pdu_housekeeping_data_json(out: &mut Response, run_avg: bool) -> u8 {
    query_json(
        out,
        "EPS_CMD_get_pdu_housekeeping_data",
        eps::get_pdu_housekeeping(run_avg),
    )
    .await
}
pub async fn eps_get_pdu_active_channels_data_json(out: &mut Response, run_avg: bool) -> u8 {
    match eps::get_pdu_housekeeping(run_avg).await {
        Ok(d) => respond(out, Ok(PduActiveChannels(&d))),
        Err(e) => respond::<()>(
            out,
            Err(tcmd_err!(
                1,
                "EPS_CMD_get_pdu_housekeeping_data_eng (err {})",
                e
            )),
        ),
    }
}
pub async fn eps_get_pdu_data_for_channel_json(
    a: &EpsChannelArgs<'_>,
) -> TcmdResult<SingleChannelData> {
    let ch = parse_channel(a.channel)?;
    let d = eps::get_pdu_housekeeping(false)
        .await
        .map_err(|e| tcmd_err!(1, "EPS_CMD_get_pdu_housekeeping_data_eng (err {})", e))?;
    Ok(SingleChannelData::new(&d, ch))
}
pub async fn eps_get_pbu_housekeeping_data_json(out: &mut Response, run_avg: bool) -> u8 {
    query_json(
        out,
        "EPS_CMD_get_pbu_housekeeping_data",
        eps::get_pbu_housekeeping(run_avg),
    )
    .await
}
pub async fn eps_get_pcu_housekeeping_data_json(out: &mut Response, run_avg: bool) -> u8 {
    query_json(
        out,
        "EPS_CMD_get_pcu_housekeeping_data",
        eps::get_pcu_housekeeping(run_avg),
    )
    .await
}
pub async fn eps_get_piu_housekeeping_data_json(out: &mut Response, run_avg: bool) -> u8 {
    query_json(
        out,
        "EPS_CMD_get_piu_housekeeping_data",
        eps::get_piu_housekeeping(run_avg),
    )
    .await
}

#[derive(Serialize)]
pub struct EnabledChannels {
    pub enabled_channels: heapless::Vec<&'static str, { types::EPS_ACTIVE_CHANNEL_COUNT }>,
}

pub async fn eps_get_enabled_channels_json() -> TcmdResult<EnabledChannels> {
    let d = eps::get_pdu_housekeeping(false)
        .await
        .map_err(|e| tcmd_err!(1, "EPS_CMD_get_pdu_housekeeping_data_eng (err {})", e))?;
    Ok(EnabledChannels {
        enabled_channels: types::enabled_channel_names(
            d.stat_ch_on_bitfield,
            d.stat_ch_ext_on_bitfield,
        ),
    })
}

#[derive(Serialize)]
pub struct BatteryPercent {
    pub battery_percent: f32,
    #[serde(rename = "battery_voltage_mV")]
    pub battery_voltage_mv: i16,
}

pub async fn eps_get_current_battery_percent() -> TcmdResult<BatteryPercent> {
    let d = eps::get_pbu_housekeeping(false)
        .await
        .map_err(|e| tcmd_err!(1, "EPS_CMD_get_pbu_housekeeping_data_eng (err {})", e))?;
    let pack = &d.battery_pack_info_each_pack[0];
    Ok(BatteryPercent {
        battery_percent: types::battery_voltage_to_percent(pack),
        battery_voltage_mv: pack.vip_bp_input.voltage_mv,
    })
}

pub fn eps_power_management_set_current_threshold(
    a: &EpsSetCurrentThresholdArgs<'_>,
) -> TcmdResult<OwnedMessage> {
    let ch = EpsChannel::from_str(a.channel)
        .ok_or_else(|| tcmd_err!(3, "Unknown channel: {}", a.channel))?;
    eps::CURRENT_MA_THRESHOLD[ch as usize].store(a.threshold_ma, Ordering::Relaxed);
    Ok(OwnedMessage::new(format_args!(
        "EPS_CMD_power_management_set_current_threshold: Channel {}, {}",
        a.channel, a.threshold_ma
    )))
}
