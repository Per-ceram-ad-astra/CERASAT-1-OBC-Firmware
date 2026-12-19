//! ADCS telecommand arguments. Names follow the C argument docs in `telecommand_adcs.c`;
//! C enums are numbers (see the CubeADCS Firmware Reference Manual), C int-bools are `bool`.

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsGenericCommandArgs<'a> {
    /// Telecommand ID (0-127).
    pub id: u16,
    /// Up to 504 data bytes; for zero-parameter commands use "00".
    pub data_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsGenericTelemetryArgs {
    /// Telemetry request ID (128-255).
    pub id: u16,
    /// Number of data bytes expected (up to 504).
    pub length: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsWheelSpeedArgs {
    pub x_rpm: i16,
    pub y_rpm: i16,
    pub z_rpm: i16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsDeployMagnetometerArgs {
    pub deploy_timeout_s: u8,
}

/// A single mode/enum value (run mode, estimation mode, magnetometer mode).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsModeArgs {
    pub mode: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsAttitudeControlModeArgs {
    pub mode: u8,
    pub timeout_s: u16,
}

/// Magnetorquer duty cycles, or commanded attitude angles (degrees).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsXyzArgs {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Each is 0 (off), 1 (on) or 2 (same as before).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetPowerControlArgs {
    pub cube_control_signal: u8,
    pub cube_control_motor: u8,
    pub cube_sense1: u8,
    pub cube_sense2: u8,
    pub cube_star_power: u8,
    pub cube_wheel1_power: u8,
    pub cube_wheel2_power: u8,
    pub cube_wheel3_power: u8,
    pub motor_power: u8,
    pub gps_power: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsEnterLowPowerModeArgs {
    /// 1 keeps the attitude stable, 0 disables control (C: both do the same thing).
    pub stable_attitude: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetMagnetometerConfigArgs {
    pub mounting_transform_alpha_angle: f64,
    pub mounting_transform_beta_angle: f64,
    pub mounting_transform_gamma_angle: f64,
    pub channel_1_offset: f64,
    pub channel_2_offset: f64,
    pub channel_3_offset: f64,
    pub sensitivity_matrix_s11: f64,
    pub sensitivity_matrix_s22: f64,
    pub sensitivity_matrix_s33: f64,
    pub sensitivity_matrix_s12: f64,
    pub sensitivity_matrix_s13: f64,
    pub sensitivity_matrix_s21: f64,
    pub sensitivity_matrix_s23: f64,
    pub sensitivity_matrix_s31: f64,
    pub sensitivity_matrix_s32: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetUnixTimeSaveModeArgs {
    pub save_now: bool,
    pub save_on_update: bool,
    pub save_periodic: bool,
    pub period_s: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetSgp4OrbitParamsArgs {
    pub inclination: f64,
    pub eccentricity: f64,
    pub ascending_node_right_ascension: f64,
    pub perigee_argument: f64,
    pub b_star_drag_term: f64,
    pub mean_motion: f64,
    pub mean_anomaly: f64,
    /// Integer part is the year, fractional part the day.
    pub epoch: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetEstimationParamsArgs {
    pub magnetometer_rate_filter_system_noise: f32,
    pub extended_kalman_filter_system_noise: f32,
    pub coarse_sun_sensor_measurement_noise: f32,
    pub sun_sensor_measurement_noise: f32,
    pub nadir_sensor_measurement_noise: f32,
    pub magnetometer_measurement_noise: f32,
    pub star_tracker_measurement_noise: f32,
    pub use_sun_sensor: bool,
    pub use_nadir_sensor: bool,
    pub use_css: bool,
    pub use_star_tracker: bool,
    pub nadir_sensor_terminator_test: bool,
    pub automatic_magnetometer_recovery: bool,
    pub magnetometer_mode: u8,
    pub magnetometer_selection_for_raw_magnetometer_telemetry: u8,
    pub automatic_estimation_transition_due_to_rate_sensor_errors: bool,
    pub error_counter_reset_period_min: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetAugmentedSgp4ParamsArgs {
    pub incl_coefficient: f64,
    pub raan_coefficient: f64,
    pub ecc_coefficient: f64,
    pub aop_coefficient: f64,
    pub time_coefficient: f64,
    pub pos_coefficient: f64,
    pub maximum_position_error: f64,
    pub augmented_sgp4_filter: u8,
    pub xp_coefficient: f64,
    pub yp_coefficient: f64,
    pub gps_roll_over: u8,
    pub position_sd: f64,
    pub velocity_sd: f64,
    pub min_satellites: u8,
    pub time_gain: f64,
    pub max_lag: f64,
    pub min_samples: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsTrackingTargetArgs {
    pub longitude: f32,
    pub latitude: f32,
    pub altitude: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetRateGyroConfigArgs {
    pub gyro1: u8,
    pub gyro2: u8,
    pub gyro3: u8,
    pub x_rate_offset: f64,
    pub y_rate_offset: f64,
    pub z_rate_offset: f64,
    pub rate_sensor_mult: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsFileIndexArgs {
    pub file_index: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsFileChecksumArgs<'a> {
    /// CRC16 of the file as 2 hex bytes, e.g. "AB12".
    pub checksum_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSaveImageArgs {
    /// 0 = camera 1, 1 = camera 2, 2 = star tracker.
    pub camera_select: u8,
    /// 0 = 1024px, 1 = 512px, 2 = 256px, 3 = 128px, 4 = 64px.
    pub image_size: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsCommissioningTelemetryArgs {
    /// Commissioning step 1-18.
    pub step: u8,
    /// 1 or 2.
    pub log_number: u8,
    /// 0 = primary SD, 1 = secondary SD.
    pub sd_destination: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetCommissioningModesArgs {
    /// Commissioning step 1-18.
    pub step: u8,
    pub timeout_s: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsSetSdLogConfigArgs<'a> {
    /// 1 or 2.
    pub which_log: u8,
    /// 10-byte log selection bitmask.
    pub log_bitmask_hex: &'a str,
    pub log_period_s: u16,
    /// 0 = primary SD, 1 = secondary SD.
    pub which_sd: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsWhichLogArgs {
    pub which_log: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsDownloadIndexFileArgs {
    pub index_offset: u16,
    /// 1-32 (other values read 32).
    pub num_to_read: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsConvertToJpgByIndexArgs {
    pub file_index: u16,
    pub quality_factor: u8,
    pub white_balance: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcsConvertToJpgByChecksumArgs<'a> {
    pub checksum_hex: &'a str,
    pub quality_factor: u8,
    pub white_balance: u8,
}
