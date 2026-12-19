//! ADCS telecommands. Port of `telecommands/telecommand_adcs.c`.
//!
//! Getters respond with the C JSON field names; setters respond `{"message":"Success"}`.
//! Errors carry the C status code.

use waxsat_obc_logic::adcs::{self as a, id};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::{log_message, timekeeping};
use waxsat_obc_telecommands::args::adcs::*;
use embassy_time::Timer;
use serde::Serialize;

use super::{Hex, Message, TcmdResult, parse_hex};
use crate::adcs::{self, AdcsResult, COMMISSIONING_DELAY, MAX_FRAME_LEN};
use crate::tcmd_err;

fn ok(r: AdcsResult<()>) -> TcmdResult<Message<'static>> {
    r.map(|()| Message { message: "Success" })
        .map_err(|e| tcmd_err!(e, "ADCS command failed (err {})", e))
}

fn got<T>(r: AdcsResult<T>) -> TcmdResult<T> {
    r.map_err(|e| tcmd_err!(e, "ADCS telemetry request failed (err {})", e))
}

/// Signed fixed-point value as the C `(int16_t)(x * scale)` little-endian bytes.
fn fixed16(x: f64, scale: f64) -> [u8; 2] {
    ((x * scale) as i16).to_le_bytes()
}

fn parse_checksum(s: &str) -> TcmdResult<u16> {
    let mut b = [0u8; 2];
    match parse_hex(s, &mut b) {
        Ok(d) if d.len() == 2 => Ok(u16::from_be_bytes(b)),
        _ => Err(tcmd_err!(
            5,
            "Incorrect checksum length (should be 2 hex bytes)"
        )),
    }
}

// ---------------------------------------------------------------- generic

pub fn adcs_generic_command(
    a: &AdcsGenericCommandArgs<'_>,
    bootloader: bool,
) -> TcmdResult<Message<'static>> {
    if a.id > 255 {
        return Err(tcmd_err!(
            6,
            "Invalid ADCS command or telemetry request ID (err 6)"
        ));
    }
    if a.id > 127 {
        return Err(tcmd_err!(
            5,
            "ADCS telemetry request ID received, not command ID (err 5)"
        ));
    }
    let mut buf = [0u8; MAX_FRAME_LEN];
    let data =
        parse_hex(a.data_hex, &mut buf).map_err(|e| tcmd_err!(8, "{}", e.message.as_str()))?;
    let cmd = a.id as u8;
    let mut r = adcs::command_ex(cmd, data, !bootloader);
    // A zero-parameter command was given as "00".
    if r == Err(a::ERROR_FLAG_WRONG_LENGTH) && data.len() == 1 {
        r = if bootloader {
            adcs::bootloader_raw(cmd)
        } else {
            adcs::command(cmd, &[])
        };
    }
    ok(r)
}

#[derive(Serialize)]
pub struct GenericTelemetry<'a> {
    data_hex: Hex<'a>,
}

pub fn adcs_generic_telemetry_request(
    a: &AdcsGenericTelemetryArgs,
    out: &mut super::Response,
) -> u8 {
    let mut buf = [0u8; MAX_FRAME_LEN];
    let r = (|| {
        if a.id < 128 {
            return Err(tcmd_err!(
                5,
                "ADCS command ID received, not telemetry request ID (err 5)"
            ));
        }
        if a.id > 255 {
            return Err(tcmd_err!(
                6,
                "Invalid ADCS command or telemetry request ID (err 6)"
            ));
        }
        let len = (a.length as usize).min(MAX_FRAME_LEN);
        let status = adcs::request_telemetry(a.id as u8, &mut buf[..len]);
        let comms = adcs::get_communication_status().map_err(|e| {
            tcmd_err!(
                1,
                "ADCS failed to check communications status telemetry (err {})",
                e
            )
        })?;
        if comms.i2c_tlm_error != 0 {
            if let Err(e) = adcs::clear_errors() {
                return Err(tcmd_err!(
                    3,
                    "ADCS failed to send ADCS_Clear_Status command (err {})",
                    e
                ));
            }
            return Err(tcmd_err!(
                3,
                "Insufficient number of bits receieved for generic ADCS telemetry request"
            ));
        }
        status.map_err(|e| tcmd_err!(1, "ADCS telemetry request failed (err {})", e))?;
        Ok(len)
    })();
    match r {
        Ok(len) => super::respond(
            out,
            Ok(GenericTelemetry {
                data_hex: Hex(&buf[..len]),
            }),
        ),
        Err(e) => super::respond::<()>(out, Err(e)),
    }
}

// ---------------------------------------------------------------- simple commands

pub fn adcs_ack() -> TcmdResult<a::CmdAck> {
    let (ack, status) = adcs::cmd_ack();
    if status != 0 && status != ack.error_flag {
        return Err(tcmd_err!(
            status,
            "ADCS telemetry request failed (err {})",
            status
        ));
    }
    Ok(ack)
}

pub fn adcs_set_wheel_speed(a: &AdcsWheelSpeedArgs) -> TcmdResult<Message<'static>> {
    let mut d = [0u8; 6];
    d[0..2].copy_from_slice(&a.x_rpm.to_le_bytes());
    d[2..4].copy_from_slice(&a.y_rpm.to_le_bytes());
    d[4..6].copy_from_slice(&a.z_rpm.to_le_bytes());
    ok(adcs::command(id::SET_WHEEL_SPEED, &d))
}

pub fn adcs_reset() -> TcmdResult<Message<'static>> {
    ok(adcs::reset())
}

pub fn adcs_deploy_magnetometer(a: &AdcsDeployMagnetometerArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::command(
        id::DEPLOY_MAGNETOMETER_BOOM,
        &[a.deploy_timeout_s],
    ))
}

pub fn adcs_set_run_mode(a: &AdcsModeArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::set_run_mode(a.mode))
}

pub fn adcs_clear_errors() -> TcmdResult<Message<'static>> {
    ok(adcs::clear_errors())
}

pub fn adcs_attitude_control_mode(a: &AdcsAttitudeControlModeArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::attitude_control_mode(a.mode, a.timeout_s))
}

pub fn adcs_attitude_estimation_mode(a: &AdcsModeArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::attitude_estimation_mode(a.mode))
}

pub fn adcs_run_once() -> TcmdResult<Message<'static>> {
    ok(adcs::command(id::TRIGGER_ADCS_LOOP, &[]))
}

pub fn adcs_set_magnetometer_mode(a: &AdcsModeArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::command(
        id::SET_MODE_OF_MAGNETOMETER_OPERATION,
        &[a.mode],
    ))
}

pub fn adcs_set_magnetorquer_output(a: &AdcsXyzArgs) -> TcmdResult<Message<'static>> {
    let mut d = [0u8; 6];
    d[0..2].copy_from_slice(&fixed16(a.x, 1000.0));
    d[2..4].copy_from_slice(&fixed16(a.y, 1000.0));
    d[4..6].copy_from_slice(&fixed16(a.z, 1000.0));
    ok(adcs::command(id::SET_MAGNETORQUER_OUTPUT, &d))
}

pub fn adcs_save_config() -> TcmdResult<Message<'static>> {
    ok(adcs::command(id::SAVE_CONFIG, &[]))
}

pub fn adcs_save_orbit_params() -> TcmdResult<Message<'static>> {
    ok(adcs::command(id::SAVE_ORBIT_PARAMS, &[]))
}

pub fn adcs_set_power_control(a: &AdcsSetPowerControlArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::set_power_control([
        a.cube_control_signal,
        a.cube_control_motor,
        a.cube_sense1,
        a.cube_sense2,
        a.cube_star_power,
        a.cube_wheel1_power,
        a.cube_wheel2_power,
        a.cube_wheel3_power,
        a.motor_power,
        a.gps_power,
    ]))
}

pub fn adcs_enter_low_power_mode(a: &AdcsEnterLowPowerModeArgs) -> TcmdResult<Message<'static>> {
    if a.stable_attitude > 1 {
        return Err(tcmd_err!(
            1,
            "Stable-attitude mode must be 0 (off) or 1 (on); got {}",
            a.stable_attitude
        ));
    }
    adcs::disable_peripherals_and_sd_logs()
        .map_err(|e| tcmd_err!(e, "Failed to disable ADCS peripherals"))?;
    Ok(Message { message: "Success" })
}

pub async fn adcs_track_sun() -> TcmdResult<Message<'static>> {
    let state =
        adcs::get_current_state_1().map_err(|e| tcmd_err!(e, "Failed to get ADCS state"))?;
    // Sun tracking (an XYZ mode) needs steady-state Y-momentum or an XYZ mode first.
    if !(a::CONTROL_MODE_Y_WHEEL_STEADY_STATE..=a::CONTROL_MODE_RWHEEL_TARGET_TRACKING)
        .contains(&state.control_mode)
    {
        return Err(tcmd_err!(
            12,
            "ADCS not stabilised! ADCS must be stabilised before switching to sun-tracking mode"
        ));
    }
    use a::{POWER_OFF as OFF, POWER_ON as ON};
    adcs::set_power_control([ON, ON, ON, ON, OFF, ON, ON, ON, OFF, OFF])
        .map_err(|e| tcmd_err!(e, "Failed to set ADCS power control"))?;
    Timer::after(COMMISSIONING_DELAY).await;
    adcs::attitude_estimation_mode(a::ESTIMATION_MODE_MEMS_GYRO_EKF)
        .map_err(|e| tcmd_err!(e, "Failed to set ADCS estimation mode"))?;
    Timer::after(COMMISSIONING_DELAY).await;
    adcs::attitude_control_mode(a::CONTROL_MODE_RWHEEL_SUN_TRACKING, 600)
        .map_err(|e| tcmd_err!(e, "Failed to set ADCS control mode"))?;
    adcs::disable_sd_logging().map_err(|e| tcmd_err!(e, "Failed to stop SD logging"))?;
    Ok(Message { message: "Success" })
}

pub fn adcs_set_magnetometer_config(
    a: &AdcsSetMagnetometerConfigArgs,
) -> TcmdResult<Message<'static>> {
    let vals = [
        (a.mounting_transform_alpha_angle, 100.0),
        (a.mounting_transform_beta_angle, 100.0),
        (a.mounting_transform_gamma_angle, 100.0),
        (a.channel_1_offset, 1000.0),
        (a.channel_2_offset, 1000.0),
        (a.channel_3_offset, 1000.0),
        (a.sensitivity_matrix_s11, 1000.0),
        (a.sensitivity_matrix_s22, 1000.0),
        (a.sensitivity_matrix_s33, 1000.0),
        (a.sensitivity_matrix_s12, 1000.0),
        (a.sensitivity_matrix_s13, 1000.0),
        (a.sensitivity_matrix_s21, 1000.0),
        (a.sensitivity_matrix_s23, 1000.0),
        (a.sensitivity_matrix_s31, 1000.0),
        (a.sensitivity_matrix_s32, 1000.0),
    ];
    let mut d = [0u8; 30];
    for (i, (v, scale)) in vals.iter().enumerate() {
        d[i * 2..i * 2 + 2].copy_from_slice(&fixed16(*v, *scale));
    }
    ok(adcs::command(id::SET_MAGNETOMETER_CONFIG, &d))
}

pub fn adcs_bootloader_clear_errors() -> TcmdResult<Message<'static>> {
    ok(adcs::bootloader_raw(id::BOOTLOADER_CLEAR_ERRORS))
}

pub fn adcs_set_unix_time_save_mode(
    a: &AdcsSetUnixTimeSaveModeArgs,
) -> TcmdResult<Message<'static>> {
    let flags = a.save_now as u8 | ((a.save_on_update as u8) << 1) | ((a.save_periodic as u8) << 2);
    ok(adcs::command(
        id::SET_UNIX_TIME_SAVE_TO_FLASH,
        &[flags, a.period_s],
    ))
}

pub fn adcs_set_sgp4_orbit_params(a: &AdcsSetSgp4OrbitParamsArgs) -> TcmdResult<Message<'static>> {
    let vals = [
        a.inclination,
        a.eccentricity,
        a.ascending_node_right_ascension,
        a.perigee_argument,
        a.b_star_drag_term,
        a.mean_motion,
        a.mean_anomaly,
        a.epoch,
    ];
    let mut d = [0u8; 64];
    for (i, v) in vals.iter().enumerate() {
        d[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    ok(adcs::command(id::SET_SGP4_ORBIT_PARAMETERS, &d))
}

pub fn adcs_set_commanded_attitude_angles(a: &AdcsXyzArgs) -> TcmdResult<Message<'static>> {
    let mut d = [0u8; 6];
    d[0..2].copy_from_slice(&fixed16(a.x, 100.0));
    d[2..4].copy_from_slice(&fixed16(a.y, 100.0));
    d[4..6].copy_from_slice(&fixed16(a.z, 100.0));
    ok(adcs::command(id::SET_COMMANDED_ATTITUDE_ANGLES, &d))
}

pub fn adcs_set_estimation_params(a: &AdcsSetEstimationParamsArgs) -> TcmdResult<Message<'static>> {
    let p = a::EstimationParams {
        magnetometer_rate_filter_system_noise: a.magnetometer_rate_filter_system_noise,
        extended_kalman_filter_system_noise: a.extended_kalman_filter_system_noise,
        coarse_sun_sensor_measurement_noise: a.coarse_sun_sensor_measurement_noise,
        sun_sensor_measurement_noise: a.sun_sensor_measurement_noise,
        nadir_sensor_measurement_noise: a.nadir_sensor_measurement_noise,
        magnetometer_measurement_noise: a.magnetometer_measurement_noise,
        star_tracker_measurement_noise: a.star_tracker_measurement_noise,
        use_sun_sensor: a.use_sun_sensor as u8,
        use_nadir_sensor: a.use_nadir_sensor as u8,
        use_css: a.use_css as u8,
        use_star_tracker: a.use_star_tracker as u8,
        nadir_sensor_terminator_test: a.nadir_sensor_terminator_test as u8,
        automatic_magnetometer_recovery: a.automatic_magnetometer_recovery as u8,
        magnetometer_mode: a.magnetometer_mode & 3,
        magnetometer_selection_for_raw_magnetometer_telemetry: a
            .magnetometer_selection_for_raw_magnetometer_telemetry
            & 3,
        automatic_estimation_transition_due_to_rate_sensor_errors: a
            .automatic_estimation_transition_due_to_rate_sensor_errors
            as u8,
        wheel_30s_power_up_delay: 0, // unused by the ADCS
        error_counter_reset_period_min: a.error_counter_reset_period_min,
    };
    ok(adcs::command(id::SET_ESTIMATION_PARAMETERS, &p.to_bytes()))
}

pub fn adcs_set_augmented_sgp4_params(
    a: &AdcsSetAugmentedSgp4ParamsArgs,
) -> TcmdResult<Message<'static>> {
    let mut d = [0u8; 30];
    for (i, v) in [
        a.incl_coefficient,
        a.raan_coefficient,
        a.ecc_coefficient,
        a.aop_coefficient,
        a.time_coefficient,
        a.pos_coefficient,
    ]
    .iter()
    .enumerate()
    {
        d[i * 2..i * 2 + 2].copy_from_slice(&fixed16(*v, 1000.0));
    }
    d[12] = (a.maximum_position_error * 10.0) as u8;
    d[13] = a.augmented_sgp4_filter;
    d[14..18].copy_from_slice(&((a.xp_coefficient * 1e7) as i32).to_le_bytes());
    d[18..22].copy_from_slice(&((a.yp_coefficient * 1e7) as i32).to_le_bytes());
    d[22] = a.gps_roll_over;
    d[23] = (a.position_sd * 10.0) as u8;
    d[24] = (a.velocity_sd * 100.0) as u8;
    d[25] = a.min_satellites;
    d[26] = (a.time_gain * 100.0) as u8;
    d[27] = (a.max_lag * 100.0) as u8;
    d[28..30].copy_from_slice(&a.min_samples.to_le_bytes());
    ok(adcs::command(id::SET_AUGMENTED_SGP4_PARAMETERS, &d))
}

pub fn adcs_set_tracking_controller_target_reference(
    a: &AdcsTrackingTargetArgs,
) -> TcmdResult<Message<'static>> {
    let mut d = [0u8; 12];
    d[0..4].copy_from_slice(&a.longitude.to_le_bytes());
    d[4..8].copy_from_slice(&a.latitude.to_le_bytes());
    d[8..12].copy_from_slice(&a.altitude.to_le_bytes());
    ok(adcs::command(
        id::SET_TRACKING_CONTROLLER_TARGET_REFERENCE,
        &d,
    ))
}

pub fn adcs_set_rate_gyro_config(a: &AdcsSetRateGyroConfigArgs) -> TcmdResult<Message<'static>> {
    let mut d = [0u8; 10];
    d[..3].copy_from_slice(&[a.gyro1, a.gyro2, a.gyro3]);
    d[3..5].copy_from_slice(&fixed16(a.x_rate_offset, 1000.0));
    d[5..7].copy_from_slice(&fixed16(a.y_rate_offset, 1000.0));
    d[7..9].copy_from_slice(&fixed16(a.z_rate_offset, 1000.0));
    d[9] = a.rate_sensor_mult;
    ok(adcs::command(id::SET_RATE_GYRO_CONFIG, &d))
}

pub fn adcs_save_image_to_sd(a: &AdcsSaveImageArgs) -> TcmdResult<Message<'static>> {
    if adcs::command(id::SAVE_IMAGE, &[a.camera_select, a.image_size]).is_err() {
        let (ack, _) = adcs::cmd_ack();
        return ok(if ack.error_flag == 0 {
            Ok(())
        } else {
            Err(ack.error_flag)
        });
    }
    Ok(Message { message: "Success" })
}

pub fn adcs_synchronize_unix_time() -> TcmdResult<Message<'static>> {
    ok(adcs::synchronize_unix_time())
}

pub fn adcs_set_sd_log_config(a: &AdcsSetSdLogConfigArgs<'_>) -> TcmdResult<Message<'static>> {
    let mut mask = [0u8; a::SD_LOG_BITFIELD_LENGTH_BYTES];
    parse_hex(a.log_bitmask_hex, &mut mask)?;
    ok(adcs::set_sd_log_config(
        a.which_log,
        &mask,
        a.log_period_s,
        a.which_sd,
    ))
}

pub fn adcs_format_sd() -> TcmdResult<Message<'static>> {
    ok(adcs::command(id::FORMAT_SD, &[a::MAGIC_NUMBER]))
}

pub async fn adcs_exit_bootloader() -> TcmdResult<Message<'static>> {
    // The run-program command can't be acked; check the firmware version afterwards instead.
    adcs::bootloader_raw(id::BOOTLOADER_RUN_PROGRAM)
        .map_err(|e| tcmd_err!(1, "ADCS run program command failed (err {})", e))?;
    Timer::after_millis(1000).await;
    let ident = adcs::get_identification()
        .map_err(|e| tcmd_err!(2, "ADCS identification failed (err {})", e))?;
    if ident.major_firmware_version <= 6 {
        return Err(tcmd_err!(
            3,
            "ADCS is still in the bootloader (firmware version {})",
            ident.major_firmware_version
        ));
    }
    Ok(Message { message: "Success" })
}

// ---------------------------------------------------------------- commissioning

pub async fn adcs_set_commissioning_modes(
    a: &AdcsSetCommissioningModesArgs,
) -> TcmdResult<Message<'static>> {
    let step = a::commissioning_step(a.step)
        .ok_or_else(|| tcmd_err!(1, "Commissioning step case out of range (err 1)"))?;
    adcs::set_run_mode(1).map_err(|e| tcmd_err!(1, "ADCS run mode command failed (err {})", e))?;
    Timer::after(COMMISSIONING_DELAY).await;
    adcs::set_power_control(step.power)
        .map_err(|e| tcmd_err!(1, "ADCS power control command failed (err {})", e))?;
    Timer::after(COMMISSIONING_DELAY).await;
    adcs::attitude_estimation_mode(step.estimation_mode).map_err(|e| {
        tcmd_err!(
            1,
            "ADCS attitude estimation mode command failed (err {})",
            e
        )
    })?;
    Timer::after(COMMISSIONING_DELAY).await;
    adcs::attitude_control_mode(step.control_mode, a.timeout_s)
        .map_err(|e| tcmd_err!(1, "ADCS control mode command failed (err {})", e))?;
    Ok(Message { message: "Success" })
}

pub fn adcs_request_commissioning_telemetry(
    a: &AdcsCommissioningTelemetryArgs,
) -> TcmdResult<Message<'static>> {
    if a.log_number == 0 || a.log_number > 2 {
        return Err(tcmd_err!(8, "Log number must be 1 or 2"));
    }
    if a.sd_destination > 1 {
        return Err(tcmd_err!(
            9,
            "SD destination must be 0 (primary) or 1 (secondary)"
        ));
    }
    let step = a::commissioning_step(a.step)
        .ok_or_else(|| tcmd_err!(1, "Commissioning step case out of range"))?;
    // Wait until 500ms have passed since the last ADCS loop iteration started.
    let mut tries = 0u16;
    loop {
        let s = adcs::tlm(id::TLM_EXECUTION_STATE, 3, a::AcpExecutionState::from_bytes)
            .map_err(|e| tcmd_err!(1, "ADCS execution state request failed (err {})", e))?;
        if s.time_since_iteration_start_ms > 500 {
            break;
        }
        tries += 1;
        if tries > 1000 {
            return Err(tcmd_err!(1, "Timed out waiting for the ADCS loop"));
        }
    }
    ok(adcs::set_sd_log_config(
        a.log_number,
        &a::sd_log_bitmask(step.log_bits),
        step.log_period_s,
        a.sd_destination,
    ))
}

// ---------------------------------------------------------------- SD card files

pub async fn adcs_download_index_file(
    a: &AdcsDownloadIndexFileArgs,
) -> TcmdResult<Message<'static>> {
    let mut n = a.num_to_read;
    if n == 0 || n > 32 {
        log_message!(
            LogSystem::Adcs,
            LogSeverity::Normal,
            LogSink::all_except(LogSink::FILE),
            "Number of files requested is greater than 32. Requesting 32 (the maximum)."
        );
        n = 32;
    }
    ok(adcs::log_sd_card_file_list(n, a.index_offset).await)
}

pub async fn adcs_download_sd_file_by_index(a: &AdcsFileIndexArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::save_sd_file_to_lfs_by_index(a.file_index).await)
}

pub async fn adcs_download_sd_file_by_checksum(
    a: &AdcsFileChecksumArgs<'_>,
) -> TcmdResult<Message<'static>> {
    ok(adcs::save_sd_file_to_lfs_by_checksum(parse_checksum(a.checksum_hex)?).await)
}

pub async fn adcs_erase_sd_file_by_index(a: &AdcsFileIndexArgs) -> TcmdResult<Message<'static>> {
    ok(adcs::erase_sd_file_by_index(a.file_index).await)
}

pub async fn adcs_erase_sd_file_by_checksum(
    a: &AdcsFileChecksumArgs<'_>,
) -> TcmdResult<Message<'static>> {
    ok(adcs::erase_sd_file_by_checksum(parse_checksum(a.checksum_hex)?).await)
}

#[derive(Serialize)]
pub struct JpgConversion {
    output_file_counter: u8,
}

fn jpg(r: AdcsResult<u8>) -> TcmdResult<JpgConversion> {
    r.map(|output_file_counter| JpgConversion {
        output_file_counter,
    })
    .map_err(|e| tcmd_err!(e, "ADCS JPG conversion failed (err {})", e))
}

pub async fn adcs_convert_to_jpg_by_index(
    a: &AdcsConvertToJpgByIndexArgs,
) -> TcmdResult<JpgConversion> {
    jpg(adcs::convert_to_jpg_by_index(a.file_index, a.quality_factor, a.white_balance).await)
}

pub async fn adcs_convert_to_jpg_by_checksum(
    a: &AdcsConvertToJpgByChecksumArgs<'_>,
) -> TcmdResult<JpgConversion> {
    jpg(adcs::convert_to_jpg_by_checksum(
        parse_checksum(a.checksum_hex)?,
        a.quality_factor,
        a.white_balance,
    )
    .await)
}

// ---------------------------------------------------------------- telemetry getters

macro_rules! getters {
    ($($name:ident => $tlm:ident, $len:expr, $unpack:expr;)*) => {
        $(
            pub fn $name() -> TcmdResult<impl Serialize> {
                got(adcs::tlm(id::$tlm, $len, $unpack))
            }
        )*
    };
}

getters! {
    adcs_identification => TLM_IDENTIFICATION, 8, a::Identification::from_bytes;
    adcs_program_status => TLM_BOOT_RUNNING_PROGRAM_STATUS, 6, a::ProgramStatus::from_bytes;
    adcs_communication_status => TLM_SATSTATE_COMM_STATUS, 6, a::CommsStatus::from_bytes;
    adcs_estimate_angular_rates => TLM_ESTIMATED_ANGULAR_RATES, 6, a::AngularRates::from_bytes;
    adcs_get_llh_position => TLM_SATELLITE_POSITION_LLH, 6, a::LlhPosition::from_bytes;
    adcs_get_power_control => TLM_GET_ADCS_POWER_CONTROL, 3, a::PowerControl::from_bytes;
    adcs_get_unix_time_save_mode => TLM_GET_UNIX_TIME_SAVE_TO_FLASH, 2, a::UnixTimeSaveMode::from_bytes;
    adcs_get_sgp4_orbit_params => TLM_GET_SGP4_ORBIT_PARAMETERS, 64, a::OrbitParams::from_bytes;
    adcs_rate_sensor_rates => TLM_RATE_SENSOR_RATES, 6, a::RatedSensorRates::from_bytes;
    adcs_get_wheel_speed => TLM_WHEEL_SPEED, 6, |d| a::WheelSpeed::from_bytes(d, true);
    adcs_get_magnetorquer_command => TLM_MAGNETORQUER_COMMAND, 6, a::MagnetorquerCommand::from_bytes;
    adcs_get_raw_magnetometer_values => TLM_RAW_MAGNETOMETER, 6, a::RawMagnetometerValues::from_bytes;
    adcs_estimate_fine_angular_rates => TLM_FINE_ESTIMATED_ANGULAR_RATES, 6, a::FineAngularRates::from_bytes;
    adcs_get_magnetometer_config => TLM_GET_MAGNETOMETER_CONFIG, 30, a::MagnetometerConfig::from_bytes;
    adcs_get_commanded_attitude_angles => TLM_GET_COMMANDED_ATTITUDE_ANGLES, 6, a::CommandedAngles::from_bytes;
    adcs_get_estimation_params => TLM_GET_ESTIMATION_PARAMETERS, 31, a::EstimationParams::from_bytes;
    adcs_get_augmented_sgp4_params => TLM_GET_AUGMENTED_SGP4_PARAMETERS, 30, a::AugmentedSgp4Params::from_bytes;
    adcs_get_tracking_controller_target_reference => TLM_GET_TRACKING_CONTROLLER_TARGET_REFERENCE, 12, a::TrackingControllerTarget::from_bytes;
    adcs_get_rate_gyro_config => TLM_GET_RATE_GYRO_CONFIG, 12, a::RateGyroConfig::from_bytes;
    adcs_estimated_attitude_angles => TLM_ESTIMATED_ATTITUDE_ANGLES, 6, a::EstimatedAttitudeAngles::from_bytes;
    adcs_magnetic_field_vector => TLM_MAGNETIC_FIELD_VECTOR, 6, a::MagneticFieldVector::from_bytes;
    adcs_fine_sun_vector => TLM_FINE_SUN_VECTOR, 6, a::SunOrNadirVector::from_bytes;
    adcs_nadir_vector => TLM_NADIR_VECTOR, 6, a::SunOrNadirVector::from_bytes;
    adcs_commanded_wheel_speed => TLM_WHEEL_SPEED_COMMANDS, 6, |d| a::WheelSpeed::from_bytes(d, false);
    adcs_igrf_magnetic_field_vector => TLM_IGRF_MODELLED_MAGNETIC_FIELD_VECTOR, 6, a::MagneticFieldVector::from_bytes;
    adcs_quaternion_error_vector => TLM_QUATERNION_ERROR_VECTOR, 6, a::QuaternionErrorVector::from_bytes;
    adcs_estimated_gyro_bias => TLM_ESTIMATED_GYRO_BIAS, 6, a::EstimatedGyroBias::from_bytes;
    adcs_estimation_innovation_vector => TLM_ESTIMATION_INNOVATION_VECTOR, 6, a::EstimationInnovationVector::from_bytes;
    adcs_raw_cam1_sensor => TLM_RAW_CAM1_SENSOR, 6, |d| a::RawCamSensor::from_bytes(d, 1);
    adcs_raw_cam2_sensor => TLM_RAW_CAM2_SENSOR, 6, |d| a::RawCamSensor::from_bytes(d, 2);
    adcs_raw_coarse_sun_sensor_1_to_6 => TLM_RAW_COARSE_SUN_SENSOR_1_TO_6, 6, a::RawCoarseSunSensor1To6::from_bytes;
    adcs_raw_coarse_sun_sensor_7_to_10 => TLM_RAW_COARSE_SUN_SENSOR_7_TO_10, 6, a::RawCoarseSunSensor7To10::from_bytes;
    adcs_cubecontrol_current => TLM_CUBECONTROL_CURRENT_MEASUREMENTS, 6, a::CubecontrolCurrent::from_bytes;
    adcs_measurements => TLM_ADCS_MEASUREMENTS, 72, a::Measurements::from_bytes;
    adcs_acp_execution_state => TLM_EXECUTION_STATE, 3, a::AcpExecutionState::from_bytes;
    adcs_get_current_state_1 => TLM_ADCS_STATE, 6, a::CurrentState1::from_bytes;
    adcs_get_wheel_currents => TLM_WHEEL_CURRENTS_XYZ, 6, a::WheelCurrents::from_bytes;
    adcs_get_misc_currents => TLM_ADCS_MISC_CURRENT_MEASUREMENTS, 6, a::MiscCurrents::from_bytes;
}

pub fn adcs_get_sd_log_config(a: &AdcsWhichLogArgs) -> TcmdResult<a::SdLogConfig> {
    got(adcs::get_sd_log_config(a.which_log))
}

pub fn adcs_get_cubesense_currents() -> TcmdResult<a::CubesenseCurrents> {
    // C requests 8 bytes from each frame and keeps the first 4 of each.
    let mut d = [0u8; 8];
    got(adcs::request_telemetry(
        id::TLM_CUBESENSE1_CURRENT_MEASUREMENTS,
        &mut d,
    ))?;
    let first = [d[0], d[1], d[2], d[3]];
    got(adcs::request_telemetry(
        id::TLM_CUBESENSE2_CURRENT_MEASUREMENTS,
        &mut d,
    ))?;
    let both = [
        first[0], first[1], first[2], first[3], d[0], d[1], d[2], d[3],
    ];
    Ok(a::CubesenseCurrents::from_bytes(&both))
}

#[derive(Serialize)]
pub struct AdcsUnixTime {
    current_adcs_unix_time: heapless::String<32>,
    timestamp_ms: u64,
}

pub fn adcs_get_current_unix_time() -> TcmdResult<AdcsUnixTime> {
    let ms = got(adcs::tlm(
        id::TLM_GET_CURRENT_UNIX_TIME,
        6,
        a::unix_time_ms_from_bytes,
    ))?;
    Ok(AdcsUnixTime {
        current_adcs_unix_time: timekeeping::format_utc_datetime_str_no_ms(ms),
        timestamp_ms: ms,
    })
}
