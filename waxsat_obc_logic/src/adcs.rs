//! CubeSpace CubeADCS wire formats (pure; no I/O). Port of `adcs_drivers/adcs_struct_packers.c`,
//! `adcs_types.h`, the CRC8 in `adcs_internal_drivers.c` and the SD log masks in
//! `adcs_command_ids.h`. Struct field names match the C JSON output; C enums are kept as `u8`.

use serde::Serialize;

pub const I2C_ADDRESS: u8 = 0x57;
pub const MAGIC_NUMBER: u8 = 0x5A;
pub const CRC_POLY: u8 = 0x91;

pub const ERROR_FLAG_WRONG_LENGTH: u8 = 2;
pub const ERROR_FLAG_CRC: u8 = 4;

pub const SD_LOG_BITFIELD_LENGTH_BYTES: usize = 10;

/// Command and telemetry IDs (`adcs_command_ids.h`), only those used.
pub mod id {
    pub const RESET: u8 = 1;
    pub const SET_CURRENT_UNIX_TIME: u8 = 2;
    pub const DEPLOY_MAGNETOMETER_BOOM: u8 = 7;
    pub const SET_UNIX_TIME_SAVE_TO_FLASH: u8 = 9;
    pub const ADCS_RUN_MODE: u8 = 10;
    pub const SET_ADCS_POWER_CONTROL: u8 = 11;
    pub const CLEAR_ERRORS: u8 = 12;
    pub const SET_ATTITUDE_CONTROL_MODE: u8 = 13;
    pub const SET_ATTITUDE_ESTIMATION_MODE: u8 = 14;
    pub const SET_COMMANDED_ATTITUDE_ANGLES: u8 = 15;
    pub const SET_MAGNETORQUER_OUTPUT: u8 = 16;
    pub const SET_WHEEL_SPEED: u8 = 17;
    pub const TRIGGER_ADCS_LOOP: u8 = 18;
    pub const SET_RATE_GYRO_CONFIG: u8 = 23;
    pub const SET_MAGNETOMETER_CONFIG: u8 = 26;
    pub const SET_ESTIMATION_PARAMETERS: u8 = 27;
    pub const SET_AUGMENTED_SGP4_PARAMETERS: u8 = 28;
    pub const FORMAT_SD: u8 = 33;
    pub const SET_SGP4_ORBIT_PARAMETERS: u8 = 45;
    pub const SET_TRACKING_CONTROLLER_TARGET_REFERENCE: u8 = 55;
    pub const SET_MODE_OF_MAGNETOMETER_OPERATION: u8 = 56;
    pub const CONVERT_TO_JPG_FILE: u8 = 57;
    pub const SAVE_CONFIG: u8 = 63;
    pub const SAVE_ORBIT_PARAMS: u8 = 64;
    pub const SAVE_IMAGE: u8 = 80;
    pub const BOOTLOADER_CLEAR_ERRORS: u8 = 7;
    pub const BOOTLOADER_RUN_PROGRAM: u8 = 101;
    pub const SET_SD_LOG1_CONFIG: u8 = 104;
    pub const SET_SD_LOG2_CONFIG: u8 = 105;
    pub const ERASE_FILE: u8 = 108;
    pub const LOAD_FILE_DOWNLOAD_BLOCK: u8 = 112;
    pub const ADVANCE_FILELIST_READ_PTR: u8 = 113;
    pub const RESET_FILELIST_READ_PTR: u8 = 118;
    pub const INIT_DOWNLOAD_BURST: u8 = 119;

    pub const TLM_IDENTIFICATION: u8 = 128;
    pub const TLM_BOOT_RUNNING_PROGRAM_STATUS: u8 = 129;
    pub const TLM_ADCS_STATE: u8 = 132;
    pub const TLM_JPG_CONVERSION_PROGRESS: u8 = 133;
    pub const TLM_GET_RATE_GYRO_CONFIG: u8 = 138;
    pub const TLM_GET_CURRENT_UNIX_TIME: u8 = 140;
    pub const TLM_SATSTATE_COMM_STATUS: u8 = 144;
    pub const TLM_GET_UNIX_TIME_SAVE_TO_FLASH: u8 = 145;
    pub const TLM_ESTIMATED_ATTITUDE_ANGLES: u8 = 146;
    pub const TLM_ESTIMATED_ANGULAR_RATES: u8 = 147;
    pub const TLM_SATELLITE_POSITION_LLH: u8 = 150;
    pub const TLM_MAGNETIC_FIELD_VECTOR: u8 = 151;
    pub const TLM_FINE_SUN_VECTOR: u8 = 153;
    pub const TLM_NADIR_VECTOR: u8 = 154;
    pub const TLM_RATE_SENSOR_RATES: u8 = 155;
    pub const TLM_WHEEL_SPEED: u8 = 156;
    pub const TLM_MAGNETORQUER_COMMAND: u8 = 157;
    pub const TLM_WHEEL_SPEED_COMMANDS: u8 = 158;
    pub const TLM_IGRF_MODELLED_MAGNETIC_FIELD_VECTOR: u8 = 159;
    pub const TLM_ESTIMATED_GYRO_BIAS: u8 = 161;
    pub const TLM_ESTIMATION_INNOVATION_VECTOR: u8 = 162;
    pub const TLM_QUATERNION_ERROR_VECTOR: u8 = 163;
    pub const TLM_RAW_CAM2_SENSOR: u8 = 166;
    pub const TLM_RAW_CAM1_SENSOR: u8 = 167;
    pub const TLM_RAW_COARSE_SUN_SENSOR_1_TO_6: u8 = 168;
    pub const TLM_RAW_COARSE_SUN_SENSOR_7_TO_10: u8 = 169;
    pub const TLM_RAW_MAGNETOMETER: u8 = 170;
    pub const TLM_CUBESENSE1_CURRENT_MEASUREMENTS: u8 = 171;
    pub const TLM_CUBECONTROL_CURRENT_MEASUREMENTS: u8 = 172;
    pub const TLM_WHEEL_CURRENTS_XYZ: u8 = 173;
    pub const TLM_ADCS_MEASUREMENTS: u8 = 191;
    pub const TLM_GET_ADCS_POWER_CONTROL: u8 = 197;
    pub const TLM_ADCS_MISC_CURRENT_MEASUREMENTS: u8 = 198;
    pub const TLM_GET_COMMANDED_ATTITUDE_ANGLES: u8 = 199;
    pub const TLM_GET_TRACKING_CONTROLLER_TARGET_REFERENCE: u8 = 200;
    pub const TLM_FINE_ESTIMATED_ANGULAR_RATES: u8 = 201;
    pub const TLM_GET_MAGNETOMETER_CONFIG: u8 = 204;
    pub const TLM_GET_SGP4_ORBIT_PARAMETERS: u8 = 207;
    pub const TLM_EXECUTION_STATE: u8 = 220;
    pub const TLM_GET_ESTIMATION_PARAMETERS: u8 = 223;
    pub const TLM_GET_AUGMENTED_SGP4_PARAMETERS: u8 = 227;
    pub const TLM_CUBESENSE2_CURRENT_MEASUREMENTS: u8 = 232;
    pub const TLM_FORMAT_SD: u8 = 234;
    pub const TLM_GET_SD_LOG1_CONFIG: u8 = 235;
    pub const TLM_GET_SD_LOG2_CONFIG: u8 = 236;
    pub const TLM_COMMAND_ACK: u8 = 240;
    pub const TLM_FILE_DOWNLOAD_BUFFER: u8 = 241;
    pub const TLM_DOWNLOAD_BLOCK_READY: u8 = 242;
    pub const TLM_FILE_INFO: u8 = 243;
    pub const TLM_BLOCK_CHECKSUM: u8 = 246;
}

/// ADCS power-select values for [`power_control_bytes`].
pub const POWER_OFF: u8 = 0;
pub const POWER_ON: u8 = 1;
pub const POWER_SAME: u8 = 2;

pub const CONTROL_MODE_NONE: u8 = 0;
pub const CONTROL_MODE_DETUMBLING: u8 = 1;
pub const CONTROL_MODE_Y_THOMSON_SPIN: u8 = 2;
pub const CONTROL_MODE_Y_WHEEL_INITIAL_PITCH_ACQUISITION: u8 = 3;
pub const CONTROL_MODE_Y_WHEEL_STEADY_STATE: u8 = 4;
pub const CONTROL_MODE_XYZ_WHEEL: u8 = 5;
pub const CONTROL_MODE_RWHEEL_SUN_TRACKING: u8 = 6;
pub const CONTROL_MODE_RWHEEL_TARGET_TRACKING: u8 = 7;

pub const ESTIMATION_MODE_NONE: u8 = 0;
pub const ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER: u8 = 2;
pub const ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER_WITH_PITCH: u8 = 3;
pub const ESTIMATION_MODE_FULL_STATE_EKF: u8 = 5;
pub const ESTIMATION_MODE_MEMS_GYRO_EKF: u8 = 6;

pub const FILE_TYPE_TELEMETRY_LOG: u8 = 2;
pub const FILE_TYPE_JPG_IMAGE: u8 = 3;
pub const FILE_TYPE_BMP_IMAGE: u8 = 4;
pub const FILE_TYPE_INDEX: u8 = 15;

pub const CONVERSION_RESULT_NOT_CONVERTED_YET: u8 = 0;
pub const CONVERSION_RESULT_BUSY: u8 = 3;

// ---- CRC8 (CubeSpace reflected CRC, poly 0x91) ----

const fn crc8_table() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let mut val = i as u8;
        let mut j = 0;
        while j < 8 {
            val = if val & 1 != 0 { (val ^ CRC_POLY) >> 1 } else { val >> 1 };
            j += 1;
        }
        t[i] = val;
        i += 1;
    }
    t
}

static CRC8_TABLE: [u8; 256] = crc8_table();

/// C: `ADCS_calculate_crc8_checksum` (empty input gives 0xFF).
pub fn crc8(data: &[u8]) -> u8 {
    if data.is_empty() {
        return 0xff;
    }
    data.iter().fold(0u8, |crc, &b| CRC8_TABLE[(crc ^ b) as usize])
}

// ---- little-endian helpers ----

fn u16le(d: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([d[i], d[i + 1]])
}
fn i16le(d: &[u8], i: usize) -> i16 {
    u16le(d, i) as i16
}
fn u32le(d: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]])
}
fn f32le(d: &[u8], i: usize) -> f32 {
    f32::from_bits(u32le(d, i))
}
fn f64le(d: &[u8], i: usize) -> f64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&d[i..i + 8]);
    f64::from_le_bytes(b)
}
/// Three consecutive i16 values from offset 0, each multiplied by `scale`.
fn xyz(d: &[u8], scale: i32) -> (i32, i32, i32) {
    (i16le(d, 0) as i32 * scale, i16le(d, 2) as i32 * scale, i16le(d, 4) as i32 * scale)
}
fn bit(b: u8, n: u8) -> u8 {
    (b >> n) & 1
}

// ---- telemetry structs ----

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct CmdAck {
    pub last_id: u8,
    pub processed: u8,
    pub error_flag: u8,
    pub error_index: u8,
}
impl CmdAck {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self { last_id: d[0], processed: d[1] & 1, error_flag: d[2], error_index: d[3] }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Identification {
    pub node_type: u8,
    pub interface_version: u8,
    pub major_firmware_version: u8,
    pub minor_firmware_version: u8,
    pub seconds_since_startup: u16,
    pub ms_past_second: u16,
}
impl Identification {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            node_type: d[0],
            interface_version: d[1],
            major_firmware_version: d[2],
            minor_firmware_version: d[3],
            seconds_since_startup: u16le(d, 4),
            ms_past_second: u16le(d, 6),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProgramStatus {
    pub reset_cause: u8,
    pub boot_cause: u8,
    pub boot_counter: u16,
    pub boot_program_index: u8,
    pub major_firmware_version: u8,
    pub minor_firmware_version: u8,
}
impl ProgramStatus {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            reset_cause: d[0] >> 4,
            boot_cause: d[0] & 0x0f,
            boot_counter: u16le(d, 1),
            boot_program_index: d[3],
            major_firmware_version: d[4],
            minor_firmware_version: d[5],
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CommsStatus {
    pub cmd_counter: u16,
    pub tlm_counter: u16,
    pub cmd_buffer_overrun: u8,
    pub i2c_tlm_error: u8,
    pub i2c_cmd_error: u8,
}
impl CommsStatus {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            cmd_counter: u16le(d, 0),
            tlm_counter: u16le(d, 2),
            cmd_buffer_overrun: bit(d[4], 7),
            i2c_tlm_error: bit(d[4], 4),
            i2c_cmd_error: bit(d[4], 3),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PowerControl {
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
impl PowerControl {
    pub fn from_bytes(d: &[u8]) -> Self {
        let f = |b: u8, s: u8| (b >> s) & 3;
        Self {
            cube_control_signal: f(d[0], 0),
            cube_control_motor: f(d[0], 2),
            cube_sense1: f(d[0], 4),
            cube_sense2: f(d[0], 6),
            cube_star_power: f(d[1], 0),
            cube_wheel1_power: f(d[1], 2),
            cube_wheel2_power: f(d[1], 4),
            cube_wheel3_power: f(d[1], 6),
            motor_power: f(d[2], 0),
            gps_power: f(d[2], 2),
        }
    }
}

/// Encodes 10 power-select values (C argument order) into the 3-byte command payload.
pub fn power_control_bytes(p: [u8; 10]) -> [u8; 3] {
    [
        p[0] | (p[1] << 2) | (p[2] << 4) | (p[3] << 6),
        p[4] | (p[5] << 2) | (p[6] << 4) | (p[7] << 6),
        p[8] | (p[9] << 2),
    ]
}

macro_rules! xyz_struct {
    ($name:ident, $scale:expr, $x:ident, $y:ident, $z:ident) => {
        #[derive(Debug, Clone, Copy, Serialize)]
        pub struct $name {
            pub $x: i32,
            pub $y: i32,
            pub $z: i32,
        }
        impl $name {
            pub fn from_bytes(d: &[u8]) -> Self {
                let (a, b, c) = xyz(d, $scale);
                Self { $x: a, $y: b, $z: c }
            }
        }
    };
}

xyz_struct!(AngularRates, 10, x_rate_mdeg_per_sec, y_rate_mdeg_per_sec, z_rate_mdeg_per_sec);
xyz_struct!(RatedSensorRates, 10, x_mdeg_per_sec, y_mdeg_per_sec, z_mdeg_per_sec);
xyz_struct!(MagnetorquerCommand, 10, x_ms, y_ms, z_ms);
xyz_struct!(RawMagnetometerValues, 1, x_raw, y_raw, z_raw);
xyz_struct!(FineAngularRates, 1, x_mdeg_per_sec, y_mdeg_per_sec, z_mdeg_per_sec);
xyz_struct!(CommandedAngles, 10, x_mdeg, y_mdeg, z_mdeg);
xyz_struct!(EstimatedAttitudeAngles, 10, estimated_roll_angle_mdeg, estimated_pitch_angle_mdeg, estimated_yaw_angle_mdeg);
xyz_struct!(MagneticFieldVector, 10, x_nT, y_nT, z_nT);
xyz_struct!(SunOrNadirVector, 100, x_micro, y_micro, z_micro);
xyz_struct!(QuaternionErrorVector, 100, quaternion_error_q1_micro, quaternion_error_q2_micro, quaternion_error_q3_micro);
xyz_struct!(EstimatedGyroBias, 1, estimated_x_gyro_bias_mdeg_per_sec, estimated_y_gyro_bias_mdeg_per_sec, estimated_z_gyro_bias_mdeg_per_sec);
xyz_struct!(EstimationInnovationVector, 100, innovation_vector_x_micro, innovation_vector_y_micro, innovation_vector_z_micro);

#[derive(Debug, Clone, Copy, Serialize)]
pub struct LlhPosition {
    pub latitude_mdeg: i32,
    pub longitude_mdeg: i32,
    pub altitude_meters: u32,
}
impl LlhPosition {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            latitude_mdeg: i16le(d, 0) as i32 * 10,
            longitude_mdeg: i16le(d, 2) as i32 * 10,
            altitude_meters: u16le(d, 4) as u32 * 10,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct WheelSpeed {
    pub actual_wheel_speed: u8,
    pub x_rpm: i16,
    pub y_rpm: i16,
    pub z_rpm: i16,
}
impl WheelSpeed {
    pub fn from_bytes(d: &[u8], actual: bool) -> Self {
        Self { actual_wheel_speed: actual as u8, x_rpm: i16le(d, 0), y_rpm: i16le(d, 2), z_rpm: i16le(d, 4) }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct UnixTimeSaveMode {
    pub save_now: u8,
    pub save_on_update: u8,
    pub save_periodic: u8,
    pub period_s: u8,
}
impl UnixTimeSaveMode {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self { save_now: bit(d[0], 0), save_on_update: bit(d[0], 1), save_periodic: bit(d[0], 2), period_s: d[1] }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct OrbitParams {
    pub inclination_deg: f64,
    pub eccentricity: f64,
    pub ascending_node_right_ascension_deg: f64,
    pub perigee_argument_deg: f64,
    pub b_star_drag_term: f64,
    pub mean_motion_orbits_per_day: f64,
    pub mean_anomaly_deg: f64,
    pub epoch_year_point_day: f64,
}
impl OrbitParams {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            inclination_deg: f64le(d, 0),
            eccentricity: f64le(d, 8),
            ascending_node_right_ascension_deg: f64le(d, 16),
            perigee_argument_deg: f64le(d, 24),
            b_star_drag_term: f64le(d, 32),
            mean_motion_orbits_per_day: f64le(d, 40),
            mean_anomaly_deg: f64le(d, 48),
            epoch_year_point_day: f64le(d, 56),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct MagnetometerConfig {
    pub mounting_transform_alpha_angle_mdeg_per_sec: i32,
    pub mounting_transform_beta_angle_mdeg_per_sec: i32,
    pub mounting_transform_gamma_angle_mdeg_per_sec: i32,
    pub channel_1_offset_mdeg_per_sec: i16,
    pub channel_2_offset_mdeg_per_sec: i16,
    pub channel_3_offset_mdeg_per_sec: i16,
    pub sensitivity_matrix_s11_mdeg_per_sec: i16,
    pub sensitivity_matrix_s22_mdeg_per_sec: i16,
    pub sensitivity_matrix_s33_mdeg_per_sec: i16,
    pub sensitivity_matrix_s12_mdeg_per_sec: i16,
    pub sensitivity_matrix_s13_mdeg_per_sec: i16,
    pub sensitivity_matrix_s21_mdeg_per_sec: i16,
    pub sensitivity_matrix_s23_mdeg_per_sec: i16,
    pub sensitivity_matrix_s31_mdeg_per_sec: i16,
    pub sensitivity_matrix_s32_mdeg_per_sec: i16,
}
impl MagnetometerConfig {
    pub fn from_bytes(d: &[u8]) -> Self {
        let (a, b, g) = xyz(d, 10);
        Self {
            mounting_transform_alpha_angle_mdeg_per_sec: a,
            mounting_transform_beta_angle_mdeg_per_sec: b,
            mounting_transform_gamma_angle_mdeg_per_sec: g,
            channel_1_offset_mdeg_per_sec: i16le(d, 6),
            channel_2_offset_mdeg_per_sec: i16le(d, 8),
            channel_3_offset_mdeg_per_sec: i16le(d, 10),
            sensitivity_matrix_s11_mdeg_per_sec: i16le(d, 12),
            sensitivity_matrix_s22_mdeg_per_sec: i16le(d, 14),
            sensitivity_matrix_s33_mdeg_per_sec: i16le(d, 16),
            sensitivity_matrix_s12_mdeg_per_sec: i16le(d, 18),
            sensitivity_matrix_s13_mdeg_per_sec: i16le(d, 20),
            sensitivity_matrix_s21_mdeg_per_sec: i16le(d, 22),
            sensitivity_matrix_s23_mdeg_per_sec: i16le(d, 24),
            sensitivity_matrix_s31_mdeg_per_sec: i16le(d, 26),
            sensitivity_matrix_s32_mdeg_per_sec: i16le(d, 28),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct EstimationParams {
    pub magnetometer_rate_filter_system_noise: f32,
    pub extended_kalman_filter_system_noise: f32,
    pub coarse_sun_sensor_measurement_noise: f32,
    pub sun_sensor_measurement_noise: f32,
    pub nadir_sensor_measurement_noise: f32,
    pub magnetometer_measurement_noise: f32,
    pub star_tracker_measurement_noise: f32,
    pub use_sun_sensor: u8,
    pub use_nadir_sensor: u8,
    pub use_css: u8,
    pub use_star_tracker: u8,
    pub nadir_sensor_terminator_test: u8,
    pub automatic_magnetometer_recovery: u8,
    pub magnetometer_mode: u8,
    pub magnetometer_selection_for_raw_magnetometer_telemetry: u8,
    pub automatic_estimation_transition_due_to_rate_sensor_errors: u8,
    pub wheel_30s_power_up_delay: u8,
    pub error_counter_reset_period_min: u8,
}
impl EstimationParams {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            magnetometer_rate_filter_system_noise: f32le(d, 0),
            extended_kalman_filter_system_noise: f32le(d, 4),
            coarse_sun_sensor_measurement_noise: f32le(d, 8),
            sun_sensor_measurement_noise: f32le(d, 12),
            nadir_sensor_measurement_noise: f32le(d, 16),
            magnetometer_measurement_noise: f32le(d, 20),
            star_tracker_measurement_noise: f32le(d, 24),
            use_sun_sensor: bit(d[28], 0),
            use_nadir_sensor: bit(d[28], 1),
            use_css: bit(d[28], 2),
            use_star_tracker: bit(d[28], 3),
            nadir_sensor_terminator_test: bit(d[28], 4),
            automatic_magnetometer_recovery: bit(d[28], 5),
            magnetometer_mode: d[28] >> 6,
            magnetometer_selection_for_raw_magnetometer_telemetry: d[29] & 3,
            automatic_estimation_transition_due_to_rate_sensor_errors: bit(d[29], 2),
            wheel_30s_power_up_delay: bit(d[29], 3),
            error_counter_reset_period_min: d[30],
        }
    }
    /// Command payload (31 bytes).
    pub fn to_bytes(&self) -> [u8; 31] {
        let mut b = [0u8; 31];
        for (i, v) in [
            self.magnetometer_rate_filter_system_noise,
            self.extended_kalman_filter_system_noise,
            self.coarse_sun_sensor_measurement_noise,
            self.sun_sensor_measurement_noise,
            self.nadir_sensor_measurement_noise,
            self.magnetometer_measurement_noise,
            self.star_tracker_measurement_noise,
        ]
        .iter()
        .enumerate()
        {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[28] = (self.magnetometer_mode << 6)
            | (self.automatic_magnetometer_recovery << 5)
            | (self.nadir_sensor_terminator_test << 4)
            | (self.use_star_tracker << 3)
            | (self.use_css << 2)
            | (self.use_nadir_sensor << 1)
            | self.use_sun_sensor;
        b[29] = (self.wheel_30s_power_up_delay << 3)
            | (self.automatic_estimation_transition_due_to_rate_sensor_errors << 2)
            | self.magnetometer_selection_for_raw_magnetometer_telemetry;
        b[30] = self.error_counter_reset_period_min;
        b
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct AugmentedSgp4Params {
    pub incl_coefficient_milli: i16,
    pub raan_coefficient_milli: i16,
    pub ecc_coefficient_milli: i16,
    pub aop_coefficient_milli: i16,
    pub time_coefficient_milli: i16,
    pub pos_coefficient_milli: i16,
    pub maximum_position_error_milli: i32,
    pub augmented_sgp4_filter: u8,
    pub xp_coefficient_nano: i64,
    pub yp_coefficient_nano: i64,
    pub gps_roll_over: u8,
    pub position_sd_milli: i32,
    pub velocity_sd_milli: i16,
    pub min_satellites: u8,
    pub time_gain_milli: i16,
    pub max_lag_milli: i16,
    pub min_samples: u16,
}
impl AugmentedSgp4Params {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            incl_coefficient_milli: i16le(d, 0),
            raan_coefficient_milli: i16le(d, 2),
            ecc_coefficient_milli: i16le(d, 4),
            aop_coefficient_milli: i16le(d, 6),
            time_coefficient_milli: i16le(d, 8),
            pos_coefficient_milli: i16le(d, 10),
            maximum_position_error_milli: d[12] as i32 * 100,
            augmented_sgp4_filter: d[13],
            xp_coefficient_nano: u32le(d, 14) as i32 as i64 * 100,
            yp_coefficient_nano: u32le(d, 18) as i32 as i64 * 100,
            gps_roll_over: d[22],
            position_sd_milli: d[23] as i32 * 100,
            velocity_sd_milli: d[24] as i16 * 10,
            min_satellites: d[25],
            time_gain_milli: d[26] as i16 * 10,
            max_lag_milli: d[27] as i16 * 10,
            min_samples: u16le(d, 28),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct TrackingControllerTarget {
    pub longitude_degrees: f32,
    pub latitude_degrees: f32,
    pub altitude_meters: f32,
}
impl TrackingControllerTarget {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self { longitude_degrees: f32le(d, 0), latitude_degrees: f32le(d, 4), altitude_meters: f32le(d, 8) }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RateGyroConfig {
    pub gyro1: u8,
    pub gyro2: u8,
    pub gyro3: u8,
    pub x_rate_offset_mdeg_per_sec: i16,
    pub y_rate_offset_mdeg_per_sec: i16,
    pub z_rate_offset_mdeg_per_sec: i16,
    pub rate_sensor_mult: u8,
}
impl RateGyroConfig {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            gyro1: d[0],
            gyro2: d[1],
            gyro3: d[2],
            x_rate_offset_mdeg_per_sec: i16le(d, 3),
            y_rate_offset_mdeg_per_sec: i16le(d, 5),
            z_rate_offset_mdeg_per_sec: i16le(d, 7),
            rate_sensor_mult: d[9],
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RawCamSensor {
    pub which_sensor: u8,
    pub cam_centroid_x: i16,
    pub cam_centroid_y: i16,
    pub cam_capture_status: u8,
    pub cam_detection_result: u8,
}
impl RawCamSensor {
    pub fn from_bytes(d: &[u8], which_sensor: u8) -> Self {
        Self { which_sensor, cam_centroid_x: i16le(d, 0), cam_centroid_y: i16le(d, 2), cam_capture_status: d[4], cam_detection_result: d[5] }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RawCoarseSunSensor1To6 {
    pub coarse_sun_sensor_1: u8,
    pub coarse_sun_sensor_2: u8,
    pub coarse_sun_sensor_3: u8,
    pub coarse_sun_sensor_4: u8,
    pub coarse_sun_sensor_5: u8,
    pub coarse_sun_sensor_6: u8,
}
impl RawCoarseSunSensor1To6 {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            coarse_sun_sensor_1: d[0],
            coarse_sun_sensor_2: d[1],
            coarse_sun_sensor_3: d[2],
            coarse_sun_sensor_4: d[3],
            coarse_sun_sensor_5: d[4],
            coarse_sun_sensor_6: d[5],
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RawCoarseSunSensor7To10 {
    pub coarse_sun_sensor_7: u8,
    pub coarse_sun_sensor_8: u8,
    pub coarse_sun_sensor_9: u8,
    pub coarse_sun_sensor_10: u8,
}
impl RawCoarseSunSensor7To10 {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self { coarse_sun_sensor_7: d[0], coarse_sun_sensor_8: d[1], coarse_sun_sensor_9: d[2], coarse_sun_sensor_10: d[3] }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CubecontrolCurrent {
    pub cubecontrol_3v3_current_mA: f64,
    pub cubecontrol_5v_current_mA: f64,
    pub cubecontrol_vbat_current_mA: f64,
}
impl CubecontrolCurrent {
    pub fn from_bytes(d: &[u8]) -> Self {
        let f = |i| u16le(d, i) as f64 / 2.048;
        Self { cubecontrol_3v3_current_mA: f(0), cubecontrol_5v_current_mA: f(2), cubecontrol_vbat_current_mA: f(4) }
    }
}

/// C: `ADCS_measurements_struct_t` (72 bytes). Serialized as the C field names.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Measurements {
    pub magnetic_field_x_nT: i32,
    pub magnetic_field_y_nT: i32,
    pub magnetic_field_z_nT: i32,
    pub coarse_sun_x_micro: i32,
    pub coarse_sun_y_micro: i32,
    pub coarse_sun_z_micro: i32,
    pub sun_x_micro: i32,
    pub sun_y_micro: i32,
    pub sun_z_micro: i32,
    pub nadir_x_micro: i32,
    pub nadir_y_micro: i32,
    pub nadir_z_micro: i32,
    pub x_angular_rate_mdeg_per_sec: i32,
    pub y_angular_rate_mdeg_per_sec: i32,
    pub z_angular_rate_mdeg_per_sec: i32,
    pub x_wheel_speed_rpm: i16,
    pub y_wheel_speed_rpm: i16,
    pub z_wheel_speed_rpm: i16,
    pub star1_body_x_micro: i32,
    pub star1_body_y_micro: i32,
    pub star1_body_z_micro: i32,
    pub star1_orbit_x_micro: i32,
    pub star1_orbit_y_micro: i32,
    pub star1_orbit_z_micro: i32,
    pub star2_body_x_micro: i32,
    pub star2_body_y_micro: i32,
    pub star2_body_z_micro: i32,
    pub star2_orbit_x_micro: i32,
    pub star2_orbit_y_micro: i32,
    pub star2_orbit_z_micro: i32,
    pub star3_body_x_micro: i32,
    pub star3_body_y_micro: i32,
    pub star3_body_z_micro: i32,
    pub star3_orbit_x_micro: i32,
    pub star3_orbit_y_micro: i32,
    pub star3_orbit_z_micro: i32,
}
impl Measurements {
    pub fn from_bytes(d: &[u8]) -> Self {
        let s = |i: usize, k: i32| i16le(d, i * 2) as i32 * k;
        Self {
            magnetic_field_x_nT: s(0, 10),
            magnetic_field_y_nT: s(1, 10),
            magnetic_field_z_nT: s(2, 10),
            coarse_sun_x_micro: s(3, 100),
            coarse_sun_y_micro: s(4, 100),
            coarse_sun_z_micro: s(5, 100),
            sun_x_micro: s(6, 100),
            sun_y_micro: s(7, 100),
            sun_z_micro: s(8, 100),
            nadir_x_micro: s(9, 100),
            nadir_y_micro: s(10, 100),
            nadir_z_micro: s(11, 100),
            x_angular_rate_mdeg_per_sec: s(12, 10),
            y_angular_rate_mdeg_per_sec: s(13, 10),
            z_angular_rate_mdeg_per_sec: s(14, 10),
            x_wheel_speed_rpm: i16le(d, 30),
            y_wheel_speed_rpm: i16le(d, 32),
            z_wheel_speed_rpm: i16le(d, 34),
            star1_body_x_micro: s(18, 100),
            star1_body_y_micro: s(19, 100),
            star1_body_z_micro: s(20, 100),
            star1_orbit_x_micro: s(21, 100),
            star1_orbit_y_micro: s(22, 100),
            star1_orbit_z_micro: s(23, 100),
            star2_body_x_micro: s(24, 100),
            star2_body_y_micro: s(25, 100),
            star2_body_z_micro: s(26, 100),
            star2_orbit_x_micro: s(27, 100),
            star2_orbit_y_micro: s(28, 100),
            star2_orbit_z_micro: s(29, 100),
            star3_body_x_micro: s(30, 100),
            star3_body_y_micro: s(31, 100),
            star3_body_z_micro: s(32, 100),
            star3_orbit_x_micro: s(33, 100),
            star3_orbit_y_micro: s(34, 100),
            star3_orbit_z_micro: s(35, 100),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct FileInfo {
    pub file_crc16: u16,
    pub file_counter: u8,
    pub file_type: u8,
    pub busy_updating: u8,
    pub file_size: u32,
    pub file_date_time_msdos: u32,
}
impl FileInfo {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            file_type: d[0] & 0x0f,
            busy_updating: bit(d[0], 4),
            file_counter: d[1],
            file_size: u32le(d, 2),
            file_date_time_msdos: u32le(d, 6),
            file_crc16: u16le(d, 10),
        }
    }
    /// The ADCS signals the end of the file list with an all-zero entry.
    pub fn is_end_of_list(&self) -> bool {
        self.file_crc16 == 0 && self.file_date_time_msdos == 0 && self.file_size == 0
    }
}

/// C: `ADCS_file_type_enum_to_str`.
pub fn file_type_name(t: u8) -> &'static str {
    match t {
        FILE_TYPE_TELEMETRY_LOG => "TELEMETRY_LOG",
        FILE_TYPE_JPG_IMAGE => "JPG_IMAGE",
        FILE_TYPE_BMP_IMAGE => "BMP_IMAGE",
        FILE_TYPE_INDEX => "INDEX",
        _ => "UNKNOWN",
    }
}

/// MS-DOS packed date/time → (year, month, day, hour, minute, second).
pub fn msdos_datetime(v: u32) -> (u16, u8, u8, u8, u8, u8) {
    (
        (v >> 25) as u16 + 1980,
        ((v >> 21) & 0x0f) as u8,
        ((v >> 16) & 0x1f) as u8,
        ((v >> 11) & 0x1f) as u8,
        ((v >> 5) & 0x3f) as u8,
        ((v & 0x1f) << 1) as u8,
    )
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct DownloadBlockReady {
    pub ready: bool,
    pub parameter_error: bool,
    pub block_crc16: u16,
    pub block_length: u16,
}
impl DownloadBlockReady {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self { ready: d[0] & 1 != 0, parameter_error: d[0] & 2 != 0, block_crc16: u16le(d, 1), block_length: u16le(d, 3) }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct AcpExecutionState {
    pub time_since_iteration_start_ms: u16,
    pub current_execution_point: u8,
}
impl AcpExecutionState {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self { time_since_iteration_start_ms: u16le(d, 0), current_execution_point: d[2] }
    }
}

/// C: `ADCS_current_state_1_struct_t`: 4 mode fields then 36 single-bit flags (bytes 1..6).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct CurrentState1 {
    pub estimation_mode: u8,
    pub control_mode: u8,
    pub run_mode: u8,
    pub asgp4_mode: u8,
    pub cubecontrol_signal_enabled: u8,
    pub cubecontrol_motor_enabled: u8,
    pub cubesense1_enabled: u8,
    pub cubesense2_enabled: u8,
    pub cubewheel1_enabled: u8,
    pub cubewheel2_enabled: u8,
    pub cubewheel3_enabled: u8,
    pub cubestar_enabled: u8,
    pub gps_receiver_enabled: u8,
    pub gps_lna_power_enabled: u8,
    pub motor_driver_enabled: u8,
    pub sun_above_local_horizon: u8,
    pub cubesense1_comm_error: u8,
    pub cubesense2_comm_error: u8,
    pub cubecontrol_signal_comm_error: u8,
    pub cubecontrol_motor_comm_error: u8,
    pub cubewheel1_comm_error: u8,
    pub cubewheel2_comm_error: u8,
    pub cubewheel3_comm_error: u8,
    pub cubestar_comm_error: u8,
    pub magnetometer_range_error: u8,
    pub cam1_sram_overcurrent_detected: u8,
    pub cam1_3v3_overcurrent_detected: u8,
    pub cam1_sensor_busy_error: u8,
    pub cam1_sensor_detection_error: u8,
    pub sun_sensor_range_error: u8,
    pub cam2_sram_overcurrent_detected: u8,
    pub cam2_3v3_overcurrent_detected: u8,
    pub cam2_sensor_busy_error: u8,
    pub cam2_sensor_detection_error: u8,
    pub nadir_sensor_range_error: u8,
    pub rate_sensor_range_error: u8,
    pub wheel_speed_range_error: u8,
    pub coarse_sun_sensor_error: u8,
    pub startracker_match_error: u8,
    pub startracker_overcurrent_detected: u8,
}
impl CurrentState1 {
    pub fn from_bytes(d: &[u8]) -> Self {
        // Flags are consecutive bits starting at bit 4 of byte 1.
        let f = |n: u8| {
            let pos = n + 12; // bit 4 of byte 1 = absolute bit 12
            bit(d[(pos / 8) as usize], pos % 8)
        };
        Self {
            estimation_mode: d[0] & 0x0f,
            control_mode: d[0] >> 4,
            run_mode: d[1] & 3,
            asgp4_mode: (d[1] >> 2) & 3,
            cubecontrol_signal_enabled: f(0),
            cubecontrol_motor_enabled: f(1),
            cubesense1_enabled: f(2),
            cubesense2_enabled: f(3),
            cubewheel1_enabled: f(4),
            cubewheel2_enabled: f(5),
            cubewheel3_enabled: f(6),
            cubestar_enabled: f(7),
            gps_receiver_enabled: f(8),
            gps_lna_power_enabled: f(9),
            motor_driver_enabled: f(10),
            sun_above_local_horizon: f(11),
            cubesense1_comm_error: f(12),
            cubesense2_comm_error: f(13),
            cubecontrol_signal_comm_error: f(14),
            cubecontrol_motor_comm_error: f(15),
            cubewheel1_comm_error: f(16),
            cubewheel2_comm_error: f(17),
            cubewheel3_comm_error: f(18),
            cubestar_comm_error: f(19),
            magnetometer_range_error: f(20),
            cam1_sram_overcurrent_detected: f(21),
            cam1_3v3_overcurrent_detected: f(22),
            cam1_sensor_busy_error: f(23),
            cam1_sensor_detection_error: f(24),
            sun_sensor_range_error: f(25),
            cam2_sram_overcurrent_detected: f(26),
            cam2_3v3_overcurrent_detected: f(27),
            cam2_sensor_busy_error: f(28),
            cam2_sensor_detection_error: f(29),
            nadir_sensor_range_error: f(30),
            rate_sensor_range_error: f(31),
            wheel_speed_range_error: f(32),
            coarse_sun_sensor_error: f(33),
            startracker_match_error: f(34),
            startracker_overcurrent_detected: f(35),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct WheelCurrents {
    pub wheel1_current_microamps: u32,
    pub wheel2_current_microamps: u32,
    pub wheel3_current_microamps: u32,
}
impl WheelCurrents {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            wheel1_current_microamps: u16le(d, 0) as u32 * 10,
            wheel2_current_microamps: u16le(d, 2) as u32 * 10,
            wheel3_current_microamps: u16le(d, 4) as u32 * 10,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CubesenseCurrents {
    pub cubesense1_3v3_current_microamps: u32,
    pub cubesense1_sram_current_microamps: u32,
    pub cubesense2_3v3_current_microamps: u32,
    pub cubesense2_sram_current_microamps: u32,
}
impl CubesenseCurrents {
    /// `d`: CubeSense 1 frame's first 4 bytes then CubeSense 2 frame's first 4 bytes.
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            cubesense1_3v3_current_microamps: u16le(d, 0) as u32 * 100,
            cubesense1_sram_current_microamps: u16le(d, 2) as u32 * 100,
            cubesense2_3v3_current_microamps: u16le(d, 4) as u32 * 100,
            cubesense2_sram_current_microamps: u16le(d, 6) as u32 * 100,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct MiscCurrents {
    pub cubestar_current_microamps: u32,
    pub torquer_current_microamps: u32,
    pub cubestar_mcu_temperature_mdeg_celsius: i32,
}
impl MiscCurrents {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self {
            cubestar_current_microamps: u16le(d, 0) as u32 * 10,
            torquer_current_microamps: u16le(d, 2) as u32 * 100,
            cubestar_mcu_temperature_mdeg_celsius: i16le(d, 4) as i32 * 10,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ConversionProgress {
    pub progress_percentage: u8,
    pub conversion_result: u8,
    pub output_file_counter: u8,
}
impl ConversionProgress {
    pub fn from_bytes(d: &[u8]) -> Self {
        Self { progress_percentage: d[0], conversion_result: d[1], output_file_counter: d[2] }
    }
}

/// C: `ADCS_pack_to_unix_time_ms`.
pub fn unix_time_ms_from_bytes(d: &[u8]) -> u64 {
    u32le(d, 0) as u64 * 1000 + u16le(d, 4) as u64
}

/// The 6-byte payload for "set current unix time".
pub fn unix_time_bytes(ms: u64) -> [u8; 6] {
    let mut b = [0u8; 6];
    b[..4].copy_from_slice(&((ms / 1000) as u32).to_le_bytes());
    b[4..].copy_from_slice(&((ms % 1000) as u16).to_le_bytes());
    b
}

// ---- SD logging masks ----

/// Bit positions in the 80-bit SD log bitfield (`ADCS_SD_LOG_MASK_*`).
pub mod log_bit {
    pub const COMMUNICATION_STATUS: u8 = 0;
    pub const MAGNETORQUER_COMMAND: u8 = 7;
    pub const WHEEL_SPEED_COMMANDS: u8 = 8;
    pub const MAGNETIC_FIELD_VECTOR: u8 = 9;
    pub const FINE_SUN_VECTOR: u8 = 11;
    pub const NADIR_VECTOR: u8 = 12;
    pub const RATE_SENSOR_RATES: u8 = 13;
    pub const WHEEL_SPEED: u8 = 14;
    pub const CUBECONTROL_CURRENT_MEASUREMENTS: u8 = 22;
    pub const ESTIMATED_ATTITUDE_ANGLES: u8 = 28;
    pub const ESTIMATED_ANGULAR_RATES: u8 = 30;
    pub const SATELLITE_POSITION_LLH: u8 = 33;
    pub const IGRF_MODELLED_MAGNETIC_FIELD_VECTOR: u8 = 35;
    pub const ESTIMATED_GYRO_BIAS: u8 = 37;
    pub const ESTIMATION_INNOVATION_VECTOR: u8 = 38;
    pub const QUATERNION_ERROR_VECTOR: u8 = 39;
    pub const RAW_GPS_STATUS: u8 = 42;
    pub const RAW_GPS_TIME: u8 = 43;
    pub const RAW_GPS_X: u8 = 44;
    pub const RAW_GPS_Y: u8 = 45;
    pub const RAW_GPS_Z: u8 = 46;
    pub const RAW_CAM2_SENSOR: u8 = 47;
    pub const RAW_CAM1_SENSOR: u8 = 48;
    pub const RAW_CSS_1_TO_6: u8 = 49;
    pub const RAW_CSS_7_TO_10: u8 = 50;
    pub const RAW_MAGNETOMETER: u8 = 51;
    pub const STAR_PERFORMANCE1: u8 = 52;
    pub const STAR_1_RAW_DATA: u8 = 54;
    pub const STAR_2_RAW_DATA: u8 = 55;
    pub const STAR_3_RAW_DATA: u8 = 56;
    pub const FINE_ESTIMATED_ANGULAR_RATES: u8 = 59;
    pub const STAR_PERFORMANCE2: u8 = 64;
}

/// C: `ADCS_combine_sd_log_bitmasks`, with each mask given as its bit position.
pub fn sd_log_bitmask(bits: &[u8]) -> [u8; SD_LOG_BITFIELD_LENGTH_BYTES] {
    let mut m = [0u8; SD_LOG_BITFIELD_LENGTH_BYTES];
    for &b in bits {
        m[(b / 8) as usize] |= 1 << (b % 8);
    }
    m
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct SdLogConfig {
    pub which_log: u8,
    pub log_bitmask: [u8; SD_LOG_BITFIELD_LENGTH_BYTES],
    pub log_period_s: u16,
    pub which_sd: u8,
}
impl SdLogConfig {
    pub fn from_bytes(d: &[u8], which_log: u8) -> Self {
        let mut log_bitmask = [0u8; SD_LOG_BITFIELD_LENGTH_BYTES];
        log_bitmask.copy_from_slice(&d[..SD_LOG_BITFIELD_LENGTH_BYTES]);
        Self { which_log, log_bitmask, log_period_s: u16le(d, 10), which_sd: d[12] }
    }
}

/// The 13-byte "set SD log config" payload.
pub fn sd_log_config_bytes(mask: &[u8; SD_LOG_BITFIELD_LENGTH_BYTES], period_s: u16, which_sd: u8) -> [u8; 13] {
    let mut b = [0u8; 13];
    b[..10].copy_from_slice(mask);
    b[10..12].copy_from_slice(&period_s.to_le_bytes());
    b[12] = which_sd;
    b
}

/// Commissioning step settings (`TCMDEXEC_adcs_set_commissioning_modes` and
/// `TCMDEXEC_adcs_request_commissioning_telemetry`), for steps 1-18.
pub struct CommissioningStep {
    /// Power-select values, in `ADCS_set_power_control` argument order.
    pub power: [u8; 10],
    pub estimation_mode: u8,
    pub control_mode: u8,
    pub log_period_s: u16,
    pub log_bits: &'static [u8],
}

pub fn commissioning_step(step: u8) -> Option<CommissioningStep> {
    use log_bit::*;
    const ON: u8 = POWER_ON;
    const OFF: u8 = POWER_OFF;
    const SAME: u8 = POWER_SAME;
    const BASIC: [u8; 10] = [ON, ON, OFF, OFF, OFF, OFF, OFF, OFF, OFF, OFF];
    const Y_WHEEL: [u8; 10] = [ON, ON, OFF, OFF, OFF, OFF, ON, OFF, OFF, OFF];
    const CUBESENSE: [u8; 10] = [SAME, SAME, ON, ON, SAME, SAME, SAME, SAME, SAME, SAME];
    const CUBESTAR: [u8; 10] = [SAME, SAME, SAME, SAME, ON, SAME, SAME, SAME, SAME, SAME];
    const WHEELS: [u8; 10] = [ON, ON, SAME, SAME, SAME, ON, ON, ON, SAME, SAME];
    const SUN: [u8; 10] = [ON, ON, ON, ON, SAME, ON, ON, ON, SAME, SAME];
    const GPS: [u8; 10] = [SAME, SAME, SAME, SAME, SAME, SAME, SAME, SAME, SAME, ON];
    const DETUMBLE_LOGS: &[u8] = &[ESTIMATED_ANGULAR_RATES, RATE_SENSOR_RATES, RAW_MAGNETOMETER, MAGNETORQUER_COMMAND];
    const SUN_NADIR_LOGS: &[u8] = &[
        FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, RATE_SENSOR_RATES, RAW_CSS_1_TO_6, RAW_CSS_7_TO_10,
        RAW_CAM1_SENSOR, RAW_CAM2_SENSOR, FINE_SUN_VECTOR, NADIR_VECTOR,
    ];
    const STAR_LOGS: &[u8] = &[
        FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, RATE_SENSOR_RATES, STAR_PERFORMANCE1, STAR_PERFORMANCE2,
        STAR_1_RAW_DATA, STAR_2_RAW_DATA, STAR_3_RAW_DATA,
    ];
    const Y_MOMENTUM_LOGS: &[u8] = &[
        FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, RATE_SENSOR_RATES, WHEEL_SPEED, MAGNETIC_FIELD_VECTOR,
        SATELLITE_POSITION_LLH,
    ];
    const XYZ_LOGS: &[u8] = &[
        FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, ESTIMATED_GYRO_BIAS, ESTIMATION_INNOVATION_VECTOR,
        MAGNETIC_FIELD_VECTOR, RATE_SENSOR_RATES, FINE_SUN_VECTOR, NADIR_VECTOR, WHEEL_SPEED, MAGNETORQUER_COMMAND,
        IGRF_MODELLED_MAGNETIC_FIELD_VECTOR, QUATERNION_ERROR_VECTOR, WHEEL_SPEED_COMMANDS,
    ];
    const TARGET_LOGS: &[u8] = &[
        FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, ESTIMATED_GYRO_BIAS, ESTIMATION_INNOVATION_VECTOR,
        MAGNETIC_FIELD_VECTOR, RATE_SENSOR_RATES, FINE_SUN_VECTOR, NADIR_VECTOR, WHEEL_SPEED, MAGNETORQUER_COMMAND,
        IGRF_MODELLED_MAGNETIC_FIELD_VECTOR, QUATERNION_ERROR_VECTOR, SATELLITE_POSITION_LLH, WHEEL_SPEED_COMMANDS,
    ];
    let s = |power, estimation_mode, control_mode, log_period_s, log_bits| {
        Some(CommissioningStep { power, estimation_mode, control_mode, log_period_s, log_bits })
    };
    match step {
        1 => s(BASIC, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER, CONTROL_MODE_NONE, 10, &[ESTIMATED_ANGULAR_RATES, RATE_SENSOR_RATES, RAW_MAGNETOMETER]),
        2 => s(BASIC, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER, CONTROL_MODE_DETUMBLING, 10, DETUMBLE_LOGS),
        3 => s(BASIC, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER, CONTROL_MODE_Y_THOMSON_SPIN, 10, DETUMBLE_LOGS),
        4 => s(BASIC, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER, CONTROL_MODE_NONE, 1, &[FINE_ESTIMATED_ANGULAR_RATES, RATE_SENSOR_RATES, RAW_MAGNETOMETER, CUBECONTROL_CURRENT_MEASUREMENTS]),
        5 => s(BASIC, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER, CONTROL_MODE_Y_THOMSON_SPIN, 10, &[FINE_ESTIMATED_ANGULAR_RATES, RATE_SENSOR_RATES, MAGNETIC_FIELD_VECTOR]),
        6 => s(BASIC, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER_WITH_PITCH, CONTROL_MODE_Y_THOMSON_SPIN, 10, &[FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, RATE_SENSOR_RATES, MAGNETIC_FIELD_VECTOR]),
        7 => s(Y_WHEEL, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER_WITH_PITCH, CONTROL_MODE_NONE, 1, &[FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, RATE_SENSOR_RATES, WHEEL_SPEED, MAGNETIC_FIELD_VECTOR]),
        8 => s(Y_WHEEL, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER_WITH_PITCH, CONTROL_MODE_Y_WHEEL_INITIAL_PITCH_ACQUISITION, 10, Y_MOMENTUM_LOGS),
        9 => s(Y_WHEEL, ESTIMATION_MODE_MAGNETOMETER_RATE_FILTER_WITH_PITCH, CONTROL_MODE_Y_WHEEL_STEADY_STATE, 10, Y_MOMENTUM_LOGS),
        10 => s(CUBESENSE, ESTIMATION_MODE_FULL_STATE_EKF, CONTROL_MODE_NONE, 10, SUN_NADIR_LOGS),
        11 => s(CUBESENSE, ESTIMATION_MODE_MEMS_GYRO_EKF, CONTROL_MODE_NONE, 10, SUN_NADIR_LOGS),
        12 => s(CUBESTAR, ESTIMATION_MODE_MEMS_GYRO_EKF, CONTROL_MODE_NONE, 10, STAR_LOGS),
        13 => s(CUBESTAR, ESTIMATION_MODE_MEMS_GYRO_EKF, CONTROL_MODE_NONE, 10, STAR_LOGS),
        14 => s(WHEELS, ESTIMATION_MODE_MEMS_GYRO_EKF, CONTROL_MODE_NONE, 1, &[FINE_ESTIMATED_ANGULAR_RATES, ESTIMATED_ATTITUDE_ANGLES, RATE_SENSOR_RATES, WHEEL_SPEED]),
        15 => s(WHEELS, ESTIMATION_MODE_MEMS_GYRO_EKF, CONTROL_MODE_XYZ_WHEEL, 10, XYZ_LOGS),
        16 => s(SUN, ESTIMATION_MODE_MEMS_GYRO_EKF, CONTROL_MODE_RWHEEL_SUN_TRACKING, 10, XYZ_LOGS),
        17 => s(WHEELS, ESTIMATION_MODE_MEMS_GYRO_EKF, CONTROL_MODE_RWHEEL_TARGET_TRACKING, 10, TARGET_LOGS),
        18 => s(GPS, ESTIMATION_MODE_NONE, CONTROL_MODE_NONE, 10, &[SATELLITE_POSITION_LLH, RAW_GPS_STATUS, RAW_GPS_TIME, RAW_GPS_X, RAW_GPS_Y, RAW_GPS_Z]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc8_matches_c_table() {
        assert_eq!(crc8(&[]), 0xff);
        // Table entry 1 of the reflected poly-0x91 table, computed by hand from the C loop.
        let mut v: u8 = 1;
        for _ in 0..8 {
            v = if v & 1 != 0 { (v ^ CRC_POLY) >> 1 } else { v >> 1 };
        }
        assert_eq!(crc8(&[1]), v);
        // CRC appended to a message must be stable across calls.
        assert_eq!(crc8(&[0x5a]), crc8(&[0x5a]));
        assert_ne!(crc8(&[0x5a]), crc8(&[0x5b]));
    }

    #[test]
    fn packers() {
        let ack = CmdAck::from_bytes(&[13, 1, 4, 2]);
        assert_eq!(ack, CmdAck { last_id: 13, processed: 1, error_flag: 4, error_index: 2 });
        let a = EstimatedAttitudeAngles::from_bytes(&[0xff, 0xff, 0x10, 0x00, 0, 0x80]);
        assert_eq!((a.estimated_roll_angle_mdeg, a.estimated_pitch_angle_mdeg, a.estimated_yaw_angle_mdeg), (-10, 160, -327680));
        let p = power_control_bytes([1, 2, 0, 1, 1, 1, 1, 1, 0, 1]);
        let back = PowerControl::from_bytes(&p);
        assert_eq!((back.cube_control_motor, back.cube_sense2, back.gps_power), (2, 1, 1));
        let s = CurrentState1::from_bytes(&[0x52, 0b0001_0000, 0, 0, 0, 0b1000_0000]);
        assert_eq!((s.estimation_mode, s.control_mode, s.cubecontrol_signal_enabled, s.startracker_overcurrent_detected, s.cubesense1_enabled), (2, 5, 1, 1, 0));
        let s = CurrentState1::from_bytes(&[0, 0, 0b1000_0000, 0b0000_0001, 0, 0]);
        assert_eq!((s.sun_above_local_horizon, s.cubesense1_comm_error), (1, 1));
        assert_eq!(unix_time_ms_from_bytes(&unix_time_bytes(1_700_000_000_123)), 1_700_000_000_123);
        assert_eq!(msdos_datetime((44 << 25) | (5 << 21) | (17 << 16) | (13 << 11) | (7 << 5) | 3), (2024, 5, 17, 13, 7, 6));
    }

    #[test]
    fn sd_log_masks_match_c() {
        assert_eq!(sd_log_bitmask(&[log_bit::MAGNETORQUER_COMMAND]), [0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(sd_log_bitmask(&[log_bit::ESTIMATED_ANGULAR_RATES])[3], 0x40);
        assert_eq!(sd_log_bitmask(&[log_bit::FINE_ESTIMATED_ANGULAR_RATES])[7], 0x08);
        assert_eq!(sd_log_bitmask(&[log_bit::STAR_PERFORMANCE2])[8], 0x01);
        assert_eq!(sd_log_bitmask(&[log_bit::SATELLITE_POSITION_LLH])[4], 0x02);
        assert_eq!(sd_log_bitmask(&[log_bit::RAW_CAM1_SENSOR])[6], 0x01);
        assert!(commissioning_step(0).is_none() && commissioning_step(19).is_none());
        assert_eq!(commissioning_step(17).unwrap().log_bits.len(), 14);
    }

    #[test]
    fn estimation_params_roundtrip() {
        let mut d = [0u8; 31];
        d[0..4].copy_from_slice(&0.5f32.to_le_bytes());
        d[28] = 0b1110_0101;
        d[29] = 0b0000_1110;
        d[30] = 9;
        assert_eq!(EstimationParams::from_bytes(&d).to_bytes(), d);
    }
}
