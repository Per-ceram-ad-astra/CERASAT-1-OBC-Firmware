//! Camera and boom telecommands. Port of `camera_telecommand_defs.c` and
//! `boom_deploy_telecommand_defs.c`.

use waxsat_obc_logic::eps::EpsChannel;
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_telecommands::args::payload::*;
use embassy_time::{Instant, Timer};
use serde::Serialize;

use super::{Message, OwnedMessage, TcmdResult};
use crate::{boom, camera, eps, tcmd_err};

pub async fn camera_setup() -> TcmdResult<Message<'static>> {
    camera::setup()
        .await
        .map_err(|e| tcmd_err!(e, "Error setting up camera. CAM_setup() -> {}", e))?;
    Ok(Message {
        message: "Successfully changed camera baudrate.",
    })
}

pub async fn camera_test() -> TcmdResult<Message<'static>> {
    camera::test().await.map_err(|e| {
        camera::repeated_error_log_message();
        tcmd_err!(e, "Camera test failed. CAM_test -> {}", e)
    })?;
    Ok(Message {
        message: "Camera test passed.",
    })
}

pub async fn camera_change_baud_rate(a: &CameraChangeBaudRateArgs) -> TcmdResult<OwnedMessage> {
    camera::change_baudrate(a.baud_rate).await.map_err(|e| {
        tcmd_err!(
            e,
            "Error changing baudrate to {}. Error code {}",
            a.baud_rate,
            e
        )
    })?;
    Ok(OwnedMessage::new(format_args!(
        "Camera baudrate changed to {}",
        a.baud_rate
    )))
}

pub async fn camera_capture(a: &CameraCaptureArgs<'_>) -> TcmdResult<Message<'static>> {
    let lighting = *a.lighting_mode.as_bytes().first().unwrap_or(&0);
    camera::capture_image(a.file_path, lighting)
        .await
        .map_err(|e| {
            camera::repeated_error_log_message();
            tcmd_err!(e, "Error capturing image. CAM_capture_image() -> {}", e)
        })?;
    Ok(Message {
        message: "Successfully captured image",
    })
}

pub async fn boom_deploy_timed(a: &BoomDeployTimedArgs) -> TcmdResult<Message<'static>> {
    if a.duration_ms > 14_100 {
        return Err(tcmd_err!(4, "Duration must be <= 14.1 seconds."));
    }
    let start = Instant::now();
    match a.channel {
        0 => {
            log_message!(
                LogSystem::Boom,
                LogSeverity::Normal,
                LogSink::ALL,
                "Enabling boom deploy ctrl on both channels for {} ms.",
                a.duration_ms
            );
            let _ = boom::set_burn_enabled(1, true);
            let _ = boom::set_burn_enabled(2, true);
        }
        1 | 2 => {
            let _ = boom::set_burn_enabled(a.channel, true);
            log_message!(
                LogSystem::Boom,
                LogSeverity::Normal,
                LogSink::ALL,
                "Enabling boom deploy ctrl on BOOM_CTRL_{} for {} ms.",
                a.channel,
                a.duration_ms
            );
        }
        _ => return Err(tcmd_err!(2, "Fail: Channel must be 1 or 2.")),
    }
    let duration = u64::from(a.duration_ms);
    loop {
        let elapsed = start.elapsed().as_millis();
        if elapsed >= duration {
            break;
        }
        Timer::after_millis(if elapsed < 250 { 25 } else { duration / 10 }).await;
        match eps::get_pdu_housekeeping(false).await {
            Ok(d) => {
                let v = d.vip_each_channel[EpsChannel::Boom12v as usize];
                log_message!(
                    LogSystem::Boom,
                    LogSeverity::Normal,
                    LogSink::ALL,
                    "EPS power usage: {{\"mV\":{},\"mA\":{},\"cW\":{}}}",
                    v.voltage_mv,
                    v.current_ma,
                    v.power_cw
                );
            }
            Err(e) => log_message!(
                LogSystem::Boom,
                LogSeverity::Warning,
                LogSink::ALL,
                "Error getting EPS power usage. Error code: {}",
                e
            ),
        }
    }
    boom::disable_all_burns();
    log_message!(
        LogSystem::Boom,
        LogSeverity::Normal,
        LogSink::ALL,
        "Boom deploy ctrl disabled after {} ms.",
        a.duration_ms
    );
    Ok(Message { message: "Success" })
}

#[derive(Serialize)]
pub struct BoomSelfCheck {
    boom_disabled_mV: i16,
    boom_disabled_mA: i16,
    boom_1_mA: i16,
    boom_2_mA: i16,
    boom_both_mA: i16,
    number_thresholds_status: &'static str,
    stayed_enabled_status: &'static str,
    no_overcurrent_fault_status: &'static str,
}

async fn cleanup() {
    boom::disable_all_burns();
    let _ = eps::set_channel_enabled(EpsChannel::Boom12v, false).await;
}

pub async fn boom_self_check() -> TcmdResult<BoomSelfCheck> {
    let r = boom_self_check_inner().await;
    cleanup().await;
    r
}

async fn boom_self_check_inner() -> TcmdResult<BoomSelfCheck> {
    const ON_MS: u64 = 1000;
    const WAIT_MS: u64 = 1000;
    let ch = EpsChannel::Boom12v as usize;
    let hk = |code: u8| async move {
        eps::get_pdu_housekeeping(false)
            .await
            .map_err(|_| tcmd_err!(code, "EPS data fetch failure"))
    };

    boom::disable_all_burns();
    eps::set_channel_enabled(EpsChannel::Boom12v, true)
        .await
        .map_err(|_| tcmd_err!(2, "EPS enable failure"))?;
    Timer::after_millis(WAIT_MS).await;
    let s = hk(3).await?;
    let (disabled_ma, disabled_mv) = (
        s.vip_each_channel[ch].current_ma,
        s.vip_each_channel[ch].voltage_mv,
    );

    let _ = boom::set_burn_enabled(1, true);
    Timer::after_millis(ON_MS).await;
    let boom_1_ma = hk(4).await?.vip_each_channel[ch].current_ma;
    boom::disable_all_burns();
    Timer::after_millis(WAIT_MS).await;

    let _ = boom::set_burn_enabled(2, true);
    Timer::after_millis(ON_MS).await;
    let boom_2_ma = hk(5).await?.vip_each_channel[ch].current_ma;
    boom::disable_all_burns();
    Timer::after_millis(WAIT_MS).await;

    let _ = boom::set_burn_enabled(1, true);
    let _ = boom::set_burn_enabled(2, true);
    Timer::after_millis(ON_MS).await;
    let s = hk(6).await?;
    let both_ma = s.vip_each_channel[ch].current_ma;

    let pass = |ok: bool| if ok { "PASS" } else { "FAIL" };
    Ok(BoomSelfCheck {
        boom_disabled_mV: disabled_mv,
        boom_disabled_mA: disabled_ma,
        boom_1_mA: boom_1_ma,
        boom_2_mA: boom_2_ma,
        boom_both_mA: both_ma,
        number_thresholds_status: pass(
            disabled_ma < 20
                && (200..=400).contains(&boom_1_ma)
                && (200..=400).contains(&boom_2_ma)
                && (400..=800).contains(&both_ma)
                && (11_000..=13_000).contains(&disabled_mv),
        ),
        stayed_enabled_status: pass(s.stat_ch_on_bitfield & (1 << ch) != 0),
        no_overcurrent_fault_status: pass(s.stat_ch_overcurrent_fault_bitfield & (1 << ch) == 0),
    })
}
