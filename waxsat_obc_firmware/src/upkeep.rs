//! System bootup, the bootup/operation state machine, and background upkeep. Port of
//! `system/system_bootup.c`, `rtos_tasks/rtos_bootup_operation_fsm_task.c` and
//! `rtos_tasks/rtos_background_upkeep.c`.

use waxsat_obc_logic::config;
use waxsat_obc_logic::eps::{CHANNELS, EpsChannel};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping::{self, uptime_ms};
use embassy_time::{Duration, Timer, block_for};

use crate::antenna::{self, Bus};
use crate::comms::{self, RfSwitchMode};
use crate::obc::{self, RbfState};
use crate::state::{self, OperationState};
use crate::{adcs, boom, eps, executor, fs, gnss, mpi};

const ANT_POWER_ON_BOOTUP_DURATION_MS: u64 = 800;
const BOOT_LOG_FILE_NAME: &str = "obc_boot_log.jsonl";
const EPS_MODE_SAFETY: u8 = 2;
const EPS_MODE_EMERGENCY_LOW_POWER: u8 = 3;

fn ms_since_last_uplink() -> u32 {
    uptime_ms().wrapping_sub(state::get(
        &state::AX100_UPTIME_AT_LAST_RECEIVED_KISS_TCMD_MS,
    ))
}

// ---------------------------------------------------------------- system bootup

/// C: the init calls in `main.c` after peripheral setup.
pub async fn system_bootup() {
    eps::init_current_thresholds();
    if let Err(e) = eps::time::set_obc_time_based_on_eps_time().await {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Error,
            LogSink::ALL,
            "Bootup: EPS_set_obc_time_based_on_eps_time() -> {}",
            e
        );
    }
    disable_systems_bootup().await;
    adcs::init();
}

/// C: `SYS_disable_systems_bootup()`: everything but the stack channels off, burns off, MPI off.
async fn disable_systems_bootup() {
    let mut fail_count = 0;
    for ch in CHANNELS {
        if matches!(
            ch,
            EpsChannel::VbattStack | EpsChannel::Stack5v | EpsChannel::Stack3v3
        ) {
            continue;
        }
        if let Err(e) = eps::set_channel_enabled(ch, false).await {
            fail_count += 1;
            log_message!(
                LogSystem::Eps,
                LogSeverity::Error,
                LogSink::ALL,
                "Bootup: Error disabling EPS channel {}. Error: {}",
                ch.name(),
                e
            );
        }
    }
    if fail_count > 0 {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Error,
            LogSink::ALL,
            "Successfully disabled: {} channels. Failed to disable {} channels!",
            CHANNELS.len() - 3 - fail_count,
            fail_count
        );
    } else {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Normal,
            LogSink::ALL,
            "All non-default channels disabled successfully!"
        );
    }
    boom::disable_all_burns();
    log_message!(
        LogSystem::Boom,
        LogSeverity::Normal,
        LogSink::ALL,
        "All burns disabled!"
    );
    mpi::set_transceiver_state(mpi::TransceiverState::Inactive);
    log_message!(
        LogSystem::Boom,
        LogSeverity::Normal,
        LogSink::ALL,
        "Disabled MPI transceiver!"
    );
}

// ---------------------------------------------------------------- bootup/operation FSM

fn has_bypass_deployment_file() -> bool {
    fs::with(|f| {
        let _ = f.ensure_mounted(); // Steamroll on error.
        f.file_size("/bypass_deployment_and_enable_radio.txt")
    })
    .is_ok_and(|size| size > 0)
}

async fn have_all_antennas_deployed(bus: Bus) -> bool {
    let _ = eps::set_channel_enabled(EpsChannel::UhfAntennaDeploy3v3, true).await;
    Timer::after_millis(ANT_POWER_ON_BOOTUP_DURATION_MS).await;
    match antenna::report_deployment_status(bus) {
        Ok(s) => [
            s.antenna_1_deployed,
            s.antenna_2_deployed,
            s.antenna_3_deployed,
            s.antenna_4_deployed,
        ]
        .iter()
        .all(|&d| d != 0),
        Err(e) => {
            log_message!(
                LogSystem::AntennaDeploy,
                LogSeverity::Error,
                LogSink::ALL,
                "ANT_CMD_report_deployment_status() -> Error: {:?}",
                e
            );
            false
        }
    }
}

async fn check_for_state_transitions() {
    use OperationState::*;
    let set = state::set_operation_state_and_log_if_changed;
    let current = state::operation_state();
    if state::get(&state::AX100_UPTIME_AT_LAST_RECEIVED_KISS_TCMD_MS) > 1000 {
        return set(NominalWithRadioTx, "Condition 1: Uplink received");
    }
    if obc::get_rbf_state() == RbfState::Bench {
        return set(NominalWithoutRadioTx, "Condition 2: RBF == BENCH");
    }
    if current != NominalWithRadioTx && has_bypass_deployment_file() {
        return set(NominalWithRadioTx, "Condition 3: Bypass file exists");
    }
    let deploy_after_ms = u64::from(config::COMMS_uptime_to_start_ant_deployment_sec.get()) * 1000;
    if current == BootedAndWaiting {
        if obc::get_rbf_state() == RbfState::Flying && u64::from(uptime_ms()) > deploy_after_ms {
            return set(
                Deploying,
                "Condition 4: RBF == DEPLOY AND uptime > 60 minutes",
            );
        }
        if have_all_antennas_deployed(Bus::A).await {
            return set(
                NominalWithRadioTx,
                "Condition 5A: All antennas deployed [BUS_MCU_A]",
            );
        }
        if have_all_antennas_deployed(Bus::B).await {
            return set(
                NominalWithRadioTx,
                "Condition 5B: All antennas deployed [BUS_MCU_B]",
            );
        }
    }
    if current == Deploying {
        if have_all_antennas_deployed(Bus::A).await {
            return set(
                NominalWithRadioTx,
                "Condition 6A: All antennas deployed [BUS_MCU_A]",
            );
        }
        if have_all_antennas_deployed(Bus::B).await {
            return set(
                NominalWithRadioTx,
                "Condition 6B: All antennas deployed [BUS_MCU_B]",
            );
        }
        if uptime_ms() > 4 * 60 * 60 * 1000 {
            set(NominalWithRadioTx, "Condition 7: Uptime > 4 hours");
        }
    }
}

async fn deployment_state_execute() {
    // Alternate between the two antenna MCUs every 30 seconds.
    let bus = if uptime_ms() % 60_000 < 30_000 {
        Bus::A
    } else {
        Bus::B
    };
    let _ = eps::set_channel_enabled(EpsChannel::UhfAntennaDeploy3v3, true).await;
    Timer::after_millis(ANT_POWER_ON_BOOTUP_DURATION_MS).await;
    let _ = antenna::arm_antenna_system(bus); // Steamroll.
    let _ = antenna::start_automated_sequential_deployment(bus, 30); // Steamroll.
}

async fn pulse_led(ms: u64) {
    obc::set_external_led(true);
    Timer::after_millis(ms).await;
    obc::set_external_led(false);
}

async fn led_indication() {
    match state::operation_state() {
        OperationState::BootedAndWaiting => {
            pulse_led(40).await;
            // Blink faster in the last 5 minutes before deployment.
            let near = uptime_ms() / 1000
                >= config::COMMS_uptime_to_start_ant_deployment_sec
                    .get()
                    .saturating_sub(5 * 60);
            Timer::after_millis(if near { 333 } else { 960 }).await;
        }
        OperationState::Deploying => {
            obc::set_external_led(true);
            Timer::after_millis(100).await;
        }
        OperationState::NominalWithRadioTx => {
            pulse_led(40).await;
            Timer::after_millis(10_000).await;
        }
        OperationState::NominalWithoutRadioTx => {
            pulse_led(40).await;
            Timer::after_millis(180).await;
            pulse_led(40).await;
            Timer::after_millis(3000).await;
        }
    }
}

/// C: `TASK_bootup_operation_fsm`.
#[embassy_executor::task]
pub async fn bootup_operation_fsm() {
    Timer::after_millis(100).await;
    for i in 0..12u64 {
        obc::set_external_led((i + 1) % 2 == 1);
        Timer::after_millis(100 + i * 25).await;
    }
    Timer::after_millis(1000).await;
    loop {
        check_for_state_transitions().await;
        led_indication().await;
        if state::operation_state() == OperationState::Deploying {
            deployment_state_execute().await;
        }
        Timer::after_millis(10).await;
    }
}

// ---------------------------------------------------------------- background upkeep

#[derive(Default)]
struct Upkeep {
    last_eps_time_sync_ms: u32,
    last_beacon_ms: u32,
    last_adcs_safety_check_ms: u32,
    last_eps_monitor_ms: u32,
    wrote_boot_log: bool,
    last_agenda_run_ms: u32,
    last_agenda_max_filter_ms: u64,
}

impl Upkeep {
    async fn sync_obc_time_based_on_eps_time(&mut self) {
        let period_s = config::EPS_time_sync_period_sec.get();
        if period_s == 0 || uptime_ms().wrapping_sub(self.last_eps_time_sync_ms) / 1000 < period_s {
            return;
        }
        self.last_eps_time_sync_ms = uptime_ms();
        let status = match eps::get_system_status().await {
            Ok(s) => s,
            Err(e) => {
                log_message!(
                    LogSystem::Eps,
                    LogSeverity::Error,
                    LogSink::ALL,
                    "In time syncing, EPS_CMD_get_system_status() -> Error: {}",
                    e
                );
                return;
            }
        };
        let delta_ms = timekeeping::get_current_unix_epoch_time_ms() as i64
            - i64::from(status.unix_time_sec) * 1000;
        let threshold = i64::from(config::EPS_max_time_deviation_for_sync_ms.get());
        if delta_ms.abs() > threshold {
            log_message!(
                LogSystem::Eps,
                LogSeverity::Warning,
                LogSink::ALL,
                "EPS vs. OBC time differ by {} (> {}ms). Setting OBC time based on EPS time.",
                delta_ms,
                threshold
            );
            if let Err(e) = eps::time::set_obc_time_based_on_eps_time().await {
                log_message!(
                    LogSystem::Eps,
                    LogSeverity::Warning,
                    LogSink::ALL,
                    "EPS_set_obc_time_based_on_eps_time() -> {}",
                    e
                );
            }
        }
    }

    async fn send_beacon(&mut self) {
        if uptime_ms().wrapping_sub(self.last_beacon_ms) <= config::COMMS_beacon_interval_ms.get() {
            return;
        }
        if comms::rf_switch_mode() == RfSwitchMode::ToggleBeforeEveryBeacon {
            comms::toggle_rf_switch_state();
            Timer::after_millis(20).await; // Let the RF switch settle.
        }
        let _ = comms::send_beacon().await;
        self.last_beacon_ms = uptime_ms();
    }

    async fn disable_adcs_if_eps_enters_safety_mode(&mut self) {
        let interval = config::EPS_monitor_safety_adcs_interval_ms.get();
        if interval == 0 || uptime_ms().wrapping_sub(self.last_adcs_safety_check_ms) <= interval {
            return;
        }
        self.last_adcs_safety_check_ms = uptime_ms();
        match eps::get_system_status().await {
            Err(e) => log_message!(
                LogSystem::Eps,
                LogSeverity::Error,
                LogSink::ALL,
                "EPS/ADCS Safety: EPS_CMD_get_system_status() -> Error: {}",
                e
            ),
            Ok(s) if s.mode == EPS_MODE_SAFETY || s.mode == EPS_MODE_EMERGENCY_LOW_POWER => {
                log_message!(
                    LogSystem::Eps,
                    LogSeverity::Warning,
                    LogSink::ALL,
                    "EPS/ADCS Safety: EPS is in safety mode, disabling ADCS power channels!"
                );
                if let Err(e) = adcs::reset() {
                    log_message!(
                        LogSystem::Eps,
                        LogSeverity::Error,
                        LogSink::ALL,
                        "EPS/ADCS Safety: ADCS_reset() -> Error: {}",
                        e
                    );
                }
            }
            Ok(_) => {}
        }
    }

    async fn monitor_eps_power(&mut self) {
        if uptime_ms().wrapping_sub(self.last_eps_monitor_ms)
            <= config::EPS_monitor_interval_ms.get()
        {
            return;
        }
        match eps::monitor_and_disable_overcurrent_channels().await {
            Ok(()) => log_message!(
                LogSystem::Eps,
                LogSeverity::Debug,
                LogSink::ALL,
                "EPS overcurrent monitor checked successfully."
            ),
            Err(e) => log_message!(
                LogSystem::Eps,
                LogSeverity::Error,
                LogSink::ALL,
                "EPS_monitor_and_disable_overcurrent_channels() -> Error: {}",
                e
            ),
        }
        self.last_eps_monitor_ms = uptime_ms();
    }

    async fn reset_system_if_due() {
        let no_uplink_s = config::STM32_system_reset_no_uplink_interval_sec.get();
        let since_uplink_s = ms_since_last_uplink() / 1000;
        if no_uplink_s > 0 && since_uplink_s > no_uplink_s {
            log_message!(
                LogSystem::Obc,
                LogSeverity::Normal,
                LogSink::ALL,
                "System reset triggered due to no recent uplinks: {} sec > {} sec",
                since_uplink_s,
                no_uplink_s
            );
            block_for(Duration::from_millis(1000)); // Give time for the log to be sent.
            cortex_m::peripheral::SCB::sys_reset();
        }
        let max_uptime_s = config::STM32_system_reset_interval_sec.get();
        if max_uptime_s > 0 && u64::from(uptime_ms()) > u64::from(max_uptime_s) * 1000 {
            log_message!(
                LogSystem::Obc,
                LogSeverity::Normal,
                LogSink::ALL,
                "System reset triggered due to max uptime exceeded: {} ms > {} sec",
                uptime_ms(),
                max_uptime_s
            );
            block_for(Duration::from_millis(1000));
            cortex_m::peripheral::SCB::sys_reset();
        }
    }

    async fn update_rf_switch() {
        let since_uplink_s = ms_since_last_uplink() / 1000;
        let max_s =
            config::COMMS_max_duration_without_uplink_before_setting_default_rf_switch_mode_sec
                .get();
        let mode = comms::rf_switch_mode();
        if mode != RfSwitchMode::ToggleBeforeEveryBeacon && since_uplink_s > max_s {
            comms::set_rf_switch_mode(RfSwitchMode::ToggleBeforeEveryBeacon);
            config::COMMS_beacon_interval_ms.set(20_000); // C: COMMS_beacon_interval_ms_default_value
            log_message!(
                LogSystem::UhfRadio,
                LogSeverity::Normal,
                LogSink::ALL,
                "RF switch control mode set to default due to no uplinks: {} sec > {} sec",
                since_uplink_s,
                max_s
            );
            return;
        }
        match mode {
            RfSwitchMode::ForceAnt1 => comms::set_rf_switch_state(1),
            RfSwitchMode::ForceAnt2 => comms::set_rf_switch_state(2),
            RfSwitchMode::UseAdcsNormal | RfSwitchMode::UseAdcsFlipped => {
                let ant = comms::find_optimal_antenna_using_adcs().await;
                if ant == 0 {
                    log_message!(
                        LogSystem::Adcs,
                        LogSeverity::Error,
                        LogSink::ALL,
                        "Failed to find optimal antenna using ADCS. Resetting to TOGGLE_BEFORE_EVERY_BEACON mode."
                    );
                    comms::set_rf_switch_mode(RfSwitchMode::ToggleBeforeEveryBeacon);
                } else {
                    comms::set_rf_switch_state(if mode == RfSwitchMode::UseAdcsFlipped {
                        3 - ant
                    } else {
                        ant
                    });
                }
            }
            RfSwitchMode::ToggleBeforeEveryBeacon => {}
        }
    }

    fn write_boot_time_to_lfs(&mut self) {
        let up = uptime_ms();
        if self.wrote_boot_log || up < 68_000 {
            return;
        }
        self.wrote_boot_log = true;
        let boot_ms = timekeeping::get_current_unix_epoch_time_ms().saturating_sub(u64::from(up));
        let mut msg: heapless::String<200> = heapless::String::new();
        let _ = core::fmt::write(
            &mut msg,
            format_args!(
                "{{\"boot_datetime\":\"{}\",\"boot_unix_time_ms\":{},\"uptime_ms\":{},\"reset_reason\":\"{}\"}}\n",
                timekeeping::format_utc_datetime_str(boot_ms, timekeeping::last_sync_source()),
                boot_ms,
                up,
                obc::get_reset_cause().name()
            ),
        );
        match fs::with(|f| f.append_file(BOOT_LOG_FILE_NAME, msg.as_bytes())) {
            Ok(()) => log_message!(
                LogSystem::Obc,
                LogSeverity::Normal,
                LogSink::ALL,
                "Success writing boot log: {}",
                msg
            ),
            Err(e) => log_message!(
                LogSystem::Obc,
                LogSeverity::Error,
                LogSink::ALL,
                "Failed (LFS error {}) writing boot log: {}",
                e,
                msg
            ),
        }
    }

    fn enqueue_tcmds_from_agenda_file(&mut self) {
        let interval = config::TCMD_enqueue_from_agenda_file_interval_ms.get();
        if uptime_ms() < 65_000 || uptime_ms().wrapping_sub(self.last_agenda_run_ms) <= interval {
            return;
        }
        self.last_agenda_run_ms = uptime_ms();
        let now = timekeeping::get_current_unix_epoch_time_ms();
        let window = u64::from(interval) + u64::from(config::TCMD_enqueue_grace_period_ms.get());
        let mut min = self.last_agenda_max_filter_ms;
        if now.abs_diff(self.last_agenda_max_filter_ms) > window {
            min = now;
            if self.last_agenda_max_filter_ms != 0 {
                log_message!(
                    LogSystem::Telecommand,
                    LogSeverity::Warning,
                    LogSink::ALL,
                    "Enqueue from agenda file: Large time resync/delay detected. Potentially skipping or re-enqueuing an agenda file chunk."
                );
            }
        }
        let max = now + window;
        let _ = executor::parse_tcmds_from_file_and_enqueue(
            &config::TCMD_active_agenda_filename.get(),
            min,
            max,
            100,
        );
        self.last_agenda_max_filter_ms = max;
    }
}

/// C: `TASK_background_upkeep`.
#[embassy_executor::task]
pub async fn background_upkeep() {
    let mut u = Upkeep::default();
    Timer::after_millis(100).await;
    loop {
        u.sync_obc_time_based_on_eps_time().await;
        u.send_beacon().await;
        u.disable_adcs_if_eps_enters_safety_mode().await;
        u.monitor_eps_power().await;
        Upkeep::reset_system_if_due().await;
        Upkeep::update_rf_switch().await;
        fs::log_file_upkeep();
        gnss::store_firehose_data_to_file().await;
        gnss::discard_unwanted_rx().await;
        u.write_boot_time_to_lfs();
        u.enqueue_tcmds_from_agenda_file();
        Timer::after_millis(1000).await;
    }
}
