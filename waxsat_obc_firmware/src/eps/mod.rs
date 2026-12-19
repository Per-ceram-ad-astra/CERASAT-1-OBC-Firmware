//! EPS driver over UART5. Port of `eps_drivers/eps_internal_drivers.c`, `eps_commands.c`,
//! `eps_channel_control.c`, `eps_power_management.c`, and `rtos_eps_watchdog.c`.

pub mod time;

use core::sync::atomic::{AtomicU16, Ordering};

use waxsat_obc_logic::config;
use waxsat_obc_logic::eps::*;
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use embassy_time::{Duration, Instant, Timer};

use crate::uart::{self, Port};

const RX_TIMEOUT_BEFORE_FIRST_BYTE: Duration = Duration::from_millis(50);
const RX_TIMEOUT_BETWEEN_BYTES: Duration = Duration::from_millis(25);
const BEGIN_TAG: &[u8] = b"<cmd>";
const END_TAG: &[u8] = b"</cmd>";
const TAG_LEN: usize = 5 + 6;
/// Longest response (PIU housekeeping) plus tags and a trailing CRLF.
const MAX_RX_WITH_TAGS: usize = PIU_HOUSEKEEPING_RX_LEN + TAG_LEN + 2;

/// EPS error code (C return codes of `EPS_send_cmd_get_response`, etc.).
pub type EpsError = u8;

fn debug_hex(prefix: &str, data: &[u8]) {
    if config::EPS_ENABLE_UART_DEBUG_PRINT.get() != 0 {
        uart::debug_print(prefix);
        for b in data {
            crate::debug_print!("{b:02X} ");
        }
        uart::debug_print("\n");
    }
}

/// C: `EPS_send_cmd_get_response()`. Fills `rx` (exactly the expected length, without tags).
pub async fn send_cmd_get_response(cmd: &[u8], rx: &mut [u8]) -> Result<(), EpsError> {
    if rx.len() < EPS_DEFAULT_RX_LEN_MIN {
        return Err(1);
    }
    let mut tx: heapless::Vec<u8, 32> = heapless::Vec::new();
    let _ = tx.extend_from_slice(BEGIN_TAG);
    let _ = tx.extend_from_slice(cmd);
    let _ = tx.extend_from_slice(END_TAG);
    debug_hex("OBC->EPS DATA (no tags): ", cmd);

    let mut guard = uart::lock_rx(Port::Eps).await;
    let Some(port_rx) = guard.as_mut() else {
        return Err(2);
    };
    uart::drain(Port::Eps, port_rx).await;

    if let Err(e) = uart::write(Port::Eps, &tx) {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Error,
            LogSink::ALL,
            "OBC->EPS: tx_status != HAL_OK ({:?})",
            e
        );
        return Err(2);
    }

    let expected = rx.len() + TAG_LEN;
    let mut buf = [0u8; MAX_RX_WITH_TAGS];
    let mut n = 0;
    let start = Instant::now();
    while n < expected {
        let timeout = if n == 0 {
            match RX_TIMEOUT_BEFORE_FIRST_BYTE.checked_sub(start.elapsed()) {
                Some(t) => t,
                None => break,
            }
        } else {
            RX_TIMEOUT_BETWEEN_BYTES
        };
        let got = uart::read_some(Port::Eps, port_rx, &mut buf[n..], timeout).await;
        if got == 0 {
            if n == 0 {
                log_message!(
                    LogSystem::Eps,
                    LogSeverity::Error,
                    LogSink::ALL,
                    "EPS->OBC: timeout before first byte received"
                );
                return Err(3);
            }
            log_message!(
                LogSystem::Eps,
                LogSeverity::Warning,
                LogSink::ALL,
                "EPS->OBC: timeout between bytes"
            );
            break;
        }
        n += got;
    }
    // Allow a trailing "\r\n" to arrive and be counted, as the C ISR did.
    n += uart::read_some(Port::Eps, port_rx, &mut buf[n..], Duration::from_millis(2)).await;
    drop(guard);

    debug_hex("EPS->OBC DATA (with tags): ", &buf[..n]);
    if n == 0 {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Error,
            LogSink::ALL,
            "EPS->OBC: UART_eps_buffer_write_idx == 0"
        );
        return Err(12);
    }
    if n < TAG_LEN + EPS_DEFAULT_RX_LEN_MIN {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Error,
            LogSink::ALL,
            "EPS->OBC: response too short ({} < {})",
            n,
            TAG_LEN + EPS_DEFAULT_RX_LEN_MIN
        );
        return Err(13);
    }
    if n < expected {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Error,
            LogSink::ALL,
            "EPS->OBC: response shorter than expected ({} < {})",
            n,
            expected
        );
        return Err(14);
    }
    if n > expected + 2 {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Warning,
            LogSink::ALL,
            "EPS->OBC: response longer than expected ({} > {}+2)",
            n,
            expected
        );
        return Err(15);
    }
    rx.copy_from_slice(&buf[BEGIN_TAG.len()..BEGIN_TAG.len() + rx.len()]);
    debug_hex("EPS->OBC DATA (no tags): ", rx);

    // STAT field (Table 3-11): 0x00 and 0x80 mean success. Only a warning.
    let stat = rx[4];
    if stat != 0x00 && stat != 0x80 {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Warning,
            LogSink::ALL,
            "EPS returned an error in the STAT field: 0x{:02x} (see EPS_SICD Table 3-11)",
            stat
        );
    }
    Ok(())
}

async fn run_cmd(cc: u8, args: &[u8]) -> Result<(), EpsError> {
    let mut rx = [0u8; EPS_DEFAULT_RX_LEN_MIN];
    send_cmd_get_response(&build_command(cc, args), &mut rx).await
}

async fn query<const N: usize>(cc: u8) -> Result<[u8; N], EpsError> {
    let mut rx = [0u8; N];
    send_cmd_get_response(&build_command(cc, &[]), &mut rx).await?;
    Ok(rx)
}

pub async fn cmd_system_reset() -> Result<(), EpsError> {
    run_cmd(0xAA, &[0xA6]).await
}
pub async fn cmd_no_operation() -> Result<(), EpsError> {
    run_cmd(0x02, &[]).await
}
pub async fn cmd_cancel_operation() -> Result<(), EpsError> {
    run_cmd(0x04, &[]).await
}
pub async fn cmd_watchdog() -> Result<(), EpsError> {
    run_cmd(0x06, &[]).await
}
pub async fn cmd_output_bus_channel_on(ch: u8) -> Result<(), EpsError> {
    run_cmd(0x16, &[ch]).await
}
pub async fn cmd_output_bus_channel_off(ch: u8) -> Result<(), EpsError> {
    run_cmd(0x18, &[ch]).await
}
pub async fn cmd_switch_to_nominal_mode() -> Result<(), EpsError> {
    run_cmd(0x30, &[]).await
}
pub async fn cmd_switch_to_safety_mode() -> Result<(), EpsError> {
    run_cmd(0x32, &[]).await
}
pub async fn cmd_correct_time(time_correction_sec: i32) -> Result<(), EpsError> {
    run_cmd(0xC4, &time_correction_sec.to_le_bytes()).await
}

pub async fn get_system_status() -> Result<SystemStatus, EpsError> {
    Ok(SystemStatus::parse(
        &query::<SYSTEM_STATUS_RX_LEN>(0x40).await?,
    ))
}
pub async fn get_pdu_overcurrent_fault_state() -> Result<PduOvercurrentFaultState, EpsError> {
    Ok(PduOvercurrentFaultState::parse(
        &query::<PDU_OVERCURRENT_FAULT_STATE_RX_LEN>(0x42).await?,
    ))
}
pub async fn get_pbu_abf_placed_state() -> Result<PbuAbfPlacedState, EpsError> {
    PbuAbfPlacedState::parse(&query::<PBU_ABF_PLACED_STATE_RX_LEN>(0x44).await?)
}
pub async fn get_pdu_housekeeping(run_avg: bool) -> Result<PduHousekeeping, EpsError> {
    Ok(PduHousekeeping::parse(
        &query::<PDU_HOUSEKEEPING_RX_LEN>(if run_avg { 0x54 } else { 0x52 }).await?,
    ))
}
pub async fn get_pbu_housekeeping(run_avg: bool) -> Result<PbuHousekeeping, EpsError> {
    Ok(PbuHousekeeping::parse(
        &query::<PBU_HOUSEKEEPING_RX_LEN>(if run_avg { 0x64 } else { 0x62 }).await?,
    ))
}
pub async fn get_pcu_housekeeping(run_avg: bool) -> Result<PcuHousekeeping, EpsError> {
    Ok(PcuHousekeeping::parse(
        &query::<PCU_HOUSEKEEPING_RX_LEN>(if run_avg { 0x74 } else { 0x72 }).await?,
    ))
}
pub async fn get_piu_housekeeping(run_avg: bool) -> Result<PiuHousekeeping, EpsError> {
    Ok(PiuHousekeeping::parse(
        &query::<PIU_HOUSEKEEPING_RX_LEN>(if run_avg { 0xA4 } else { 0xA2 }).await?,
    ))
}

/// C: `EPS_set_channel_enabled()`.
pub async fn set_channel_enabled(ch: EpsChannel, enabled: bool) -> Result<(), EpsError> {
    if enabled {
        cmd_output_bus_channel_on(ch as u8).await
    } else {
        cmd_output_bus_channel_off(ch as u8).await
    }
}

/// Battery percentage of pack 0, or `None` on error.
pub async fn battery_percent() -> Option<f32> {
    get_pbu_housekeeping(false)
        .await
        .ok()
        .map(|d| battery_voltage_to_percent(&d.battery_pack_info_each_pack[0]))
}

/// C: `EPS_calculate_total_fault_count()` after a fresh query.
pub async fn total_fault_count() -> Option<u32> {
    get_pdu_overcurrent_fault_state()
        .await
        .ok()
        .map(|f| f.total_fault_count())
}

// ------------------------------------------------------------------- power management

/// Per-channel overcurrent thresholds (mA); 0 disables the check. C: `EPS_current_mA_threshhold`.
pub static CURRENT_MA_THRESHOLD: [AtomicU16; EPS_TOTAL_CHANNEL_COUNT] =
    [const { AtomicU16::new(0) }; EPS_TOTAL_CHANNEL_COUNT];

pub fn init_current_thresholds() {
    for t in CURRENT_MA_THRESHOLD.iter().take(EPS_ACTIVE_CHANNEL_COUNT) {
        t.store(1000, Ordering::Relaxed);
    }
}

/// C: `EPS_monitor_and_disable_overcurrent_channels()`.
pub async fn monitor_and_disable_overcurrent_channels() -> Result<(), EpsError> {
    let data = get_pdu_housekeeping(false).await.map_err(|e| {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Error,
            LogSink::ALL,
            "EPS_CMD_get_pdu_housekeeping_data_eng() -> Error: {}",
            e
        );
        2
    })?;
    let on = data.channels_on_bitfield();
    for ch in 0..32u8 {
        let threshold = CURRENT_MA_THRESHOLD[usize::from(ch)].load(Ordering::Relaxed);
        if on & (1 << ch) == 0 || threshold == 0 {
            continue;
        }
        if i32::from(data.vip_each_channel[usize::from(ch)].current_ma) <= i32::from(threshold) {
            continue;
        }
        match cmd_output_bus_channel_off(ch).await {
            Err(e) => log_message!(
                LogSystem::Eps,
                LogSeverity::Error,
                LogSink::ALL,
                "EPS_CMD_output_bus_channel_off({}) -> Error: {}",
                ch,
                e
            ),
            Ok(()) => log_message!(
                LogSystem::Eps,
                LogSeverity::Error,
                LogSink::ALL,
                "Channel {} was turned off. Due to a overcurrent oveflow.",
                ch
            ),
        }
    }
    Ok(())
}

/// C: `TASK_service_eps_watchdog`.
#[embassy_executor::task]
pub async fn service_eps_watchdog() {
    Timer::after_secs(10).await;
    loop {
        match cmd_watchdog().await {
            Err(e) => log_message!(
                LogSystem::Eps,
                LogSeverity::Error,
                LogSink::ALL,
                "EPS_CMD_watchdog() -> Error: {}",
                e
            ),
            Ok(()) => log_message!(
                LogSystem::Eps,
                LogSeverity::Debug,
                LogSink::ALL,
                "EPS watchdog serviced successfully."
            ),
        }
        Timer::after_secs(20).await;
    }
}
