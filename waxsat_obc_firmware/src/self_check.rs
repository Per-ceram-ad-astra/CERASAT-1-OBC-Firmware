//! System self-check. Port of `self_checks/complete_self_check.c`.

use waxsat_obc_logic::antenna::raw_temp_to_cc;
use waxsat_obc_logic::comms_packets::AX100_I2C_ADDR;
use waxsat_obc_logic::eps::{EpsChannel, battery_voltage_to_percent};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::{adcs as a, log_message, timekeeping};
use embassy_time::Timer;
use serde::Serialize;

use crate::antenna::{self, Bus};
use crate::{adcs, camera, eps, flash, fs, gnss, i2c, mpi, obc, watchdog};

#[derive(Serialize)]
pub struct SelfCheckList {
    fail: heapless::Vec<&'static str, 18>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pass: Option<heapless::Vec<&'static str, 18>>,
    fail_count: usize,
    pass_count: usize,
}

fn is_adcs_alive() -> bool {
    match adcs::get_identification() {
        Ok(id) => id.node_type == 10 && id.interface_version == 7 && id.major_firmware_version == 7,
        Err(e) => {
            log_message!(
                LogSystem::Adcs,
                LogSeverity::Error,
                LogSink::ALL,
                "ADCS_get_identification failed: status={}",
                e
            );
            false
        }
    }
}

async fn is_gnss_responsive() -> bool {
    if let Err(e) = eps::set_channel_enabled(EpsChannel::Gnss3v3, true).await {
        log_message!(
            LogSystem::Gnss,
            LogSeverity::Error,
            LogSink::ALL,
            "Error enabling GNSS power channel in self check: status={}",
            e
        );
        let _ = eps::set_channel_enabled(EpsChannel::Gnss3v3, false).await;
        return false;
    }
    log_message!(
        LogSystem::Gnss,
        LogSeverity::Debug,
        LogSink::ALL,
        "GNSS power channel enabled. Waiting for GNSS to power on (10 sec)..."
    );
    Timer::after_millis(10_000).await; // 5 s is too short; 7 s works.
    let mut rx = [0u8; 350];
    let r = gnss::send_cmd_get_response(b"log versiona once\n", &mut rx, true).await;
    let _ = eps::set_channel_enabled(EpsChannel::Gnss3v3, false).await;
    let n = match r {
        Ok(n) => n,
        Err(e) => {
            log_message!(
                LogSystem::Gnss,
                LogSeverity::Error,
                LogSink::ALL,
                "GNSS ERROR: Failed to send command to GNSS. status={}",
                e
            );
            return false;
        }
    };
    let resp = &rx[..n];
    log_message!(
        LogSystem::Gnss,
        LogSeverity::Debug,
        LogSink::ALL,
        "GNSS response ({} bytes): {}",
        n,
        core::str::from_utf8(resp).unwrap_or("<non-UTF-8>")
    );
    let has = |s: &[u8]| resp.windows(s.len()).any(|w| w == s);
    n >= 5 && has(b"#VERSIONA,") && has(b"OK") && has(b"OEM719")
}

async fn is_eps_thriving() -> bool {
    if !eps::get_system_status().await.is_ok_and(|s| s.mode == 1) {
        return false;
    }
    eps::get_pbu_housekeeping(false).await.is_ok_and(|p| {
        (1.0..=150.0).contains(&battery_voltage_to_percent(
            &p.battery_pack_info_each_pack[0],
        ))
    })
}

async fn mpi_science_rx() -> bool {
    let _ = fs::with(|f| f.make_dir("mpi_self_checks"));
    let mut path: heapless::String<65> = heapless::String::new();
    let _ = core::fmt::write(
        &mut path,
        format_args!(
            "mpi_self_checks/mpi_self_check_{}.dat",
            timekeeping::format_utc_datetime_str_no_ms(
                timekeeping::get_current_unix_epoch_time_ms()
            )
        ),
    );
    let mut ok = true;
    if let Err(e) = mpi::enable_active_mode(&path).await {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Error,
            LogSink::ALL,
            "MPI_enable_active_mode() -> {}",
            e
        );
        ok = false;
    }
    watchdog::pet();
    Timer::after_millis(10_000).await;
    watchdog::pet();
    if let Err(e) = mpi::disable_active_mode(mpi::StopReason::SelfCheckDone).await {
        log_message!(
            LogSystem::Mpi,
            LogSeverity::Error,
            LogSink::ALL,
            "MPI_disable_active_mode() -> {}",
            e
        );
        ok = false;
    }
    if !ok {
        return false;
    }
    log_message!(
        LogSystem::Mpi,
        LogSeverity::Normal,
        LogSink::ALL,
        "MPI active mode collection passed. Checking science data file..."
    );
    match mpi::validate_science_data_file(&path) {
        0 => {
            log_message!(
                LogSystem::Mpi,
                LogSeverity::Normal,
                LogSink::ALL,
                "MPI science data file is valid."
            );
            true
        }
        e => {
            log_message!(
                LogSystem::Mpi,
                LogSeverity::Error,
                LogSink::ALL,
                "MPI_validate_science_data_file() -> {}",
                e
            );
            false
        }
    }
}

async fn is_camera_responsive() -> bool {
    if camera::test().await.is_err() {
        return false;
    }
    if let Err(e) = eps::set_channel_enabled(EpsChannel::Camera3v3, false).await {
        log_message!(
            LogSystem::Boom,
            LogSeverity::Warning,
            LogSink::ALL,
            "Error disabling camera power channel in self check: status={}. Continuing.",
            e
        );
        return false;
    }
    true
}

fn is_antenna_alive(bus: Bus) -> bool {
    antenna::measure_temp(bus).is_ok_and(|raw| (-10000..=10000).contains(&raw_temp_to_cc(raw)))
}

/// C: `CTS1_run_system_self_check()` + `CTS1_self_check_struct_TO_json_list()`.
pub async fn run(show_passed: bool) -> SelfCheckList {
    let faults_start = eps::total_fault_count().await;

    let is_adcs_i2c_addr = i2c::is_device_ready(&i2c::I2C1, a::I2C_ADDRESS);
    let is_adcs_alive = is_adcs_alive();
    let t = obc::temp_get_temperature_cc().await;
    let obc_temperature = (-10000..=10000).contains(&t);
    let is_ax100_i2c_addr = i2c::is_device_ready(&i2c::I2C1, AX100_I2C_ADDR);
    let is_gnss_responsive = is_gnss_responsive().await;
    watchdog::pet();
    let is_eps_responsive = eps::get_system_status().await.is_ok();
    let is_eps_thriving = is_eps_thriving().await;
    let mpi_science_rx = mpi_science_rx().await;
    let _ = eps::set_channel_enabled(EpsChannel::Mpi12v, false).await; // Should already be off.
    let _ = eps::set_channel_enabled(EpsChannel::Mpi5v, false).await;
    let is_camera_responsive = is_camera_responsive().await;

    let _ = eps::set_channel_enabled(EpsChannel::UhfAntennaDeploy3v3, true).await;
    Timer::after_millis(800).await; // C: ANT_POWER_ON_BOOTUP_DURATION_MS
    let probe = |bus: Bus| {
        let (b, addr) = bus.i2c();
        i2c::is_device_ready(b, addr)
    };
    let is_antenna_i2c_addr_a = probe(Bus::A);
    let is_antenna_i2c_addr_b = probe(Bus::B);
    let is_antenna_a_alive = is_antenna_alive(Bus::A);
    let is_antenna_b_alive = is_antenna_alive(Bus::B);
    let _ = eps::set_channel_enabled(EpsChannel::UhfAntennaDeploy3v3, false).await;

    let flash_alive = |chip| flash::with(|f| f.is_reachable(chip)).is_ok();
    let faults_end = eps::total_fault_count().await;
    let eps_no_overcurrent_faults = match (faults_start, faults_end) {
        (Some(s), Some(e)) if s == e => true,
        (Some(s), Some(e)) => {
            log_message!(
                LogSystem::Obc,
                LogSeverity::Error,
                LogSink::ALL,
                "EPS fault count changed from {} to {}",
                s,
                e
            );
            false
        }
        _ => {
            log_message!(
                LogSystem::Obc,
                LogSeverity::Error,
                LogSink::ALL,
                "Failed to get EPS fault state"
            );
            false
        }
    };

    let results = [
        ("obc_temperature", obc_temperature),
        ("is_adcs_i2c_addr", is_adcs_i2c_addr),
        ("is_adcs_alive", is_adcs_alive),
        ("is_ax100_i2c_addr", is_ax100_i2c_addr),
        ("is_gnss_responsive", is_gnss_responsive),
        ("is_eps_responsive", is_eps_responsive),
        ("is_eps_thriving", is_eps_thriving),
        ("mpi_science_rx", mpi_science_rx),
        ("is_camera_responsive", is_camera_responsive),
        ("is_antenna_i2c_addr_a", is_antenna_i2c_addr_a),
        ("is_antenna_i2c_addr_b", is_antenna_i2c_addr_b),
        ("is_antenna_a_alive", is_antenna_a_alive),
        ("is_antenna_b_alive", is_antenna_b_alive),
        ("flash_0_alive", flash_alive(0)),
        ("flash_1_alive", flash_alive(1)),
        ("flash_2_alive", flash_alive(2)),
        ("flash_3_alive", flash_alive(3)),
        ("eps_no_overcurrent_faults", eps_no_overcurrent_faults),
    ];
    let names = |pass: bool| {
        results
            .iter()
            .filter(|r| r.1 == pass)
            .map(|r| r.0)
            .collect::<heapless::Vec<_, 18>>()
    };
    let fail = names(false);
    let pass = names(true);
    SelfCheckList {
        fail_count: fail.len(),
        pass_count: pass.len(),
        fail,
        pass: show_passed.then_some(pass),
    }
}
