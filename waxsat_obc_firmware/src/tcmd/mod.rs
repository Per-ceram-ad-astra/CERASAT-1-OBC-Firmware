//! Telecommand implementations. Each handler returns `TcmdResult<T>` where `T: Serialize`; the
//! response sent to the ground is `T` serialized as JSON, or `{"error":"..."}` with a non-zero
//! response code.

use core::fmt;

use waxsat_obc_telecommands::Telecommand;
use serde::Serialize;

pub mod adcs;
pub mod agenda;
pub mod antenna;
pub mod comms;
pub mod config;
pub mod eps;
pub mod flash;
pub mod fs;
pub mod gnss;
pub mod hw;
pub mod log;
pub mod mpi;
pub mod payload;
pub mod stm32;
pub mod system;
pub mod testing;
pub mod time;

/// Max length of a telecommand response (C: `TCMD_MAX_RESPONSE_BUFFER_LENGTH`, was 2048).
/// 4096 hex chars (one 2048-byte flash page) plus room for the JSON around them.
pub const TCMD_MAX_RESPONSE_LEN: usize = 4096 + 256;

pub type Response = heapless::Vec<u8, TCMD_MAX_RESPONSE_LEN>;

/// A failed telecommand: response code (non-zero) and message.
#[derive(Debug)]
pub struct TcmdError {
    pub code: u8,
    pub message: heapless::String<200>,
}

impl TcmdError {
    pub fn new(code: u8, args: fmt::Arguments<'_>) -> Self {
        let mut message = heapless::String::new();
        let _ = fmt::write(
            &mut waxsat_obc_logic::log::TruncatingWriter(&mut message),
            args,
        );
        Self {
            code: code.max(1),
            message,
        }
    }
}

pub type TcmdResult<T> = Result<T, TcmdError>;

/// `tcmd_err!(code, "fmt", args)` builds a [`TcmdError`].
#[macro_export]
macro_rules! tcmd_err {
    ($code:expr, $($arg:tt)*) => {
        $crate::tcmd::TcmdError::new($code, format_args!($($arg)*))
    };
}

/// Response for commands that just report success with a message.
#[derive(Serialize)]
pub struct Message<'a> {
    pub message: &'a str,
}

/// Response with a formatted message.
#[derive(Serialize)]
pub struct OwnedMessage {
    pub message: heapless::String<256>,
}

impl OwnedMessage {
    pub fn new(args: fmt::Arguments<'_>) -> Self {
        let mut message = heapless::String::new();
        let _ = fmt::write(
            &mut waxsat_obc_logic::log::TruncatingWriter(&mut message),
            args,
        );
        Self { message }
    }
}

/// Serializes bytes as an uppercase hex string, without a temporary buffer.
pub struct Hex<'a>(pub &'a [u8]);

impl core::fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        waxsat_obc_telecommands::hex::encode_to(f, self.0, "")
    }
}

impl Serialize for Hex<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// Parse a hex argument into `buf`, returning the filled prefix.
pub fn parse_hex<'b>(s: &str, buf: &'b mut [u8]) -> TcmdResult<&'b [u8]> {
    let n = waxsat_obc_telecommands::hex::decode_into(s, buf)
        .map_err(|e| tcmd_err!(1, "Error parsing hex arg: {:?}", e))?;
    Ok(&buf[..n])
}

#[derive(Serialize)]
struct ErrorResponse<'a> {
    error: &'a str,
}

/// Response code used when the response doesn't fit the buffer.
pub const RESPONSE_TOO_LARGE_CODE: u8 = 251;

/// Serialize a handler result into `out`; returns the response code (0 = success).
pub fn respond<T: Serialize>(out: &mut Response, r: TcmdResult<T>) -> u8 {
    fn ser<T: Serialize>(out: &mut Response, v: &T) -> bool {
        out.clear();
        let _ = out.resize_default(TCMD_MAX_RESPONSE_LEN);
        match serde_json_core::to_slice(v, out) {
            Ok(n) => {
                out.truncate(n);
                true
            }
            Err(_) => {
                out.clear();
                false
            }
        }
    }
    let code = match &r {
        Ok(v) => {
            if ser(out, v) {
                0
            } else {
                RESPONSE_TOO_LARGE_CODE
            }
        }
        Err(e) => {
            ser(out, &ErrorResponse { error: &e.message });
            e.code
        }
    };
    if out.is_empty() {
        let _ = out.extend_from_slice(br#"{"error":"response too large for buffer"}"#);
    }
    code
}

/// Execute a parsed telecommand, writing its JSON response into `out`.
pub async fn dispatch(tcmd: Telecommand<'_>, out: &mut Response) -> u8 {
    use Telecommand as T;
    match tcmd {
        // ---- System ----
        T::hello_world(_) => respond(out, system::hello_world()),
        T::obc_firmware_version(_) => respond(out, system::obc_firmware_version()),
        T::core_system_stats(_) => respond(out, system::core_system_stats().await),
        T::get_all_system_thermal_info(_) => {
            respond(out, system::get_all_system_thermal_info().await)
        }
        T::available_telecommands(a) => respond(out, system::available_telecommands(&a)),
        T::reboot(_) => respond(out, system::reboot().await),
        T::exec_blob_from_fs(a) => system::exec_blob_from_fs(&a, out),
        T::system_self_check_failures_as_json(_) => {
            respond(out, system::system_self_check(false).await)
        }
        T::system_self_check_as_json(_) => respond(out, system::system_self_check(true).await),
        T::obc_get_rbf_state(_) => respond(out, system::obc_get_rbf_state()),

        // ---- Testing ----
        T::echo_back_args(a) => respond(out, testing::echo_back_args(&a)),
        T::echo_back_uint32_args(a) => respond(out, testing::echo_back_uint32_args(&a)),
        T::run_all_unit_tests(_) => respond(out, testing::run_all_unit_tests()),
        T::demo_blocking_delay(a) => respond(out, testing::demo_blocking_delay(&a)),
        T::demo_os_delay(a) => respond(out, testing::demo_os_delay(&a).await),

        // ---- Timekeeping ----
        T::get_system_time(_) => respond(out, time::get_system_time()),
        T::set_system_time(a) => respond(out, time::set_system_time(&a)),
        T::set_system_time_approx(a) => respond(out, time::set_system_time_approx(&a)),
        T::correct_system_time(a) => respond(out, time::correct_system_time(&a)),
        T::set_obc_time_based_on_eps_time(_) => {
            respond(out, time::set_obc_time_based_on_eps_time().await)
        }
        T::set_obc_time_based_on_gnss_time(_) => {
            respond(out, time::set_obc_time_based_on_gnss_time().await)
        }
        T::set_obc_time_based_on_gnss_pps(_) => {
            respond(out, time::set_obc_time_based_on_gnss_pps().await)
        }
        T::set_eps_time_based_on_obc_time(_) => {
            respond(out, time::set_eps_time_based_on_obc_time().await)
        }

        // ---- Configuration ----
        T::config_set_int_var(a) => respond(out, config::config_set_int_var(&a)),
        T::config_set_str_var(a) => respond(out, config::config_set_str_var(&a)),
        T::config_get_int_var_json(a) => respond(out, config::config_get_int_var_json(&a)),
        T::config_get_str_var_json(a) => respond(out, config::config_get_str_var_json(&a)),
        T::config_get_all_vars_jsonl(_) => respond(out, config::config_get_all_vars_jsonl()),
        T::config_get_all_int_vars_json(_) => respond(out, config::config_get_all_int_vars_json()),

        // ---- EPS ----
        T::eps_watchdog(_) => respond(out, eps::eps_watchdog().await),
        T::eps_system_reset(_) => respond(out, eps::eps_system_reset().await),
        T::eps_no_operation(_) => respond(out, eps::eps_no_operation().await),
        T::eps_cancel_operation(_) => respond(out, eps::eps_cancel_operation().await),
        T::eps_switch_to_mode(a) => respond(out, eps::eps_switch_to_mode(&a).await),
        T::eps_set_channel_enabled(a) => respond(out, eps::eps_set_channel_enabled(&a).await),
        T::eps_get_system_status_json(_) => eps::eps_get_system_status_json(out).await,
        T::eps_get_pdu_overcurrent_fault_state_json(_) => {
            eps::eps_get_pdu_overcurrent_fault_state_json(out).await
        }
        T::eps_get_pbu_abf_placed_state_json(_) => {
            eps::eps_get_pbu_abf_placed_state_json(out).await
        }
        T::eps_get_pdu_data_for_channel_json(a) => {
            respond(out, eps::eps_get_pdu_data_for_channel_json(&a).await)
        }
        T::eps_get_pdu_housekeeping_data_eng_json(_) => {
            eps::eps_get_pdu_housekeeping_data_json(out, false).await
        }
        T::eps_get_pdu_active_channels_data_json(_) => {
            eps::eps_get_pdu_active_channels_data_json(out, false).await
        }
        T::eps_get_pdu_active_channels_data_run_avg_json(_) => {
            eps::eps_get_pdu_active_channels_data_json(out, true).await
        }
        T::eps_get_pdu_housekeeping_data_run_avg_json(_) => {
            eps::eps_get_pdu_housekeeping_data_json(out, true).await
        }
        T::eps_get_pbu_housekeeping_data_eng_json(_) => {
            eps::eps_get_pbu_housekeeping_data_json(out, false).await
        }
        T::eps_get_pbu_housekeeping_data_run_avg_json(_) => {
            eps::eps_get_pbu_housekeeping_data_json(out, true).await
        }
        T::eps_get_pcu_housekeeping_data_eng_json(_) => {
            eps::eps_get_pcu_housekeeping_data_json(out, false).await
        }
        T::eps_get_pcu_housekeeping_data_run_avg_json(_) => {
            eps::eps_get_pcu_housekeeping_data_json(out, true).await
        }
        T::eps_get_piu_housekeeping_data_eng_json(_) => {
            eps::eps_get_piu_housekeeping_data_json(out, false).await
        }
        T::eps_get_piu_housekeeping_data_run_avg_json(_) => {
            eps::eps_get_piu_housekeeping_data_json(out, true).await
        }
        T::eps_get_enabled_channels_json(_) => {
            respond(out, eps::eps_get_enabled_channels_json().await)
        }
        T::eps_get_current_battery_percent(_) => {
            respond(out, eps::eps_get_current_battery_percent().await)
        }
        T::eps_power_management_set_current_threshold(a) => {
            respond(out, eps::eps_power_management_set_current_threshold(&a))
        }

        // ---- Logging ----
        T::log_set_sink_enabled_state(a) => respond(out, log::log_set_sink_enabled_state(&a)),
        T::log_set_system_file_logging_enabled_state(a) => {
            respond(out, log::log_set_system_file_logging_enabled_state(&a))
        }
        T::log_report_all_sink_enabled_states(_) => {
            respond(out, log::log_report_all_sink_enabled_states())
        }
        T::log_report_all_system_file_logging_states(_) => {
            respond(out, log::log_report_all_system_file_logging_states())
        }
        T::log_set_sink_debugging_messages_state(a) => {
            respond(out, log::log_set_sink_debugging_messages_state(&a))
        }
        T::log_set_system_severity_mask(a) => respond(out, log::log_set_system_severity_mask(&a)),
        T::log_set_system_debugging_messages_state(a) => {
            respond(out, log::log_set_system_debugging_messages_state(&a))
        }
        T::log_report_messages_from_memory(a) => {
            respond(out, log::log_report_messages_from_memory(&a))
        }
        T::log_report_n_latest_messages_from_memory(a) => {
            respond(out, log::log_report_n_latest_messages_from_memory(&a))
        }

        // ---- Agenda ----
        T::agenda_fetch_json_grouped(_) => agenda::agenda_fetch_json_grouped(out),
        T::agenda_fetch_logged_jsonl(_) => respond(out, agenda::agenda_fetch_logged_jsonl()),
        T::agenda_delete_all(_) => respond(out, agenda::agenda_delete_all()),
        T::agenda_delete_by_tssent(a) => respond(out, agenda::agenda_delete_by_tssent(&a)),
        T::agenda_delete_by_name(a) => respond(out, agenda::agenda_delete_by_name(&a)),
        T::agenda_enqueue_from_file(a) => respond(out, agenda::agenda_enqueue_from_file(&a)),

        // ---- Flash ----
        T::flash_activate_each_cs(_) => respond(out, flash::flash_activate_each_cs()),
        T::flash_each_is_reachable(_) => respond(out, flash::flash_each_is_reachable()),
        T::flash_read_hex(a) => flash::flash_read_hex(&a, out),
        T::flash_write_hex(a) => respond(out, flash::flash_write_hex(&a)),
        T::flash_erase(a) => respond(out, flash::flash_erase(&a)),
        T::flash_benchmark_erase_write_read(a) => {
            respond(out, flash::flash_benchmark_erase_write_read(&a))
        }
        T::flash_reset(a) => respond(out, flash::flash_reset(&a)),
        T::flash_read_status_register(a) => respond(out, flash::flash_read_status_register(&a)),
        T::flash_force_corrupt_filesystem(a) => {
            respond(out, flash::flash_force_corrupt_filesystem(&a))
        }

        // ---- Filesystem ----
        T::fs_format_storage(_) => respond(out, fs::fs_format_storage()),
        T::fs_mount(_) => respond(out, fs::fs_mount()),
        T::fs_unmount(_) => respond(out, fs::fs_unmount()),
        T::fs_list_directory(a) => respond(out, fs::fs_list_directory(&a)),
        T::fs_list_directory_json(a) => respond(out, fs::fs_list_directory_json(&a)),
        T::fs_make_directory(a) => respond(out, fs::fs_make_directory(&a)),
        T::fs_write_file_str(a) => respond(out, fs::fs_write_file_str(&a)),
        T::fs_write_file_hex(a) => respond(out, fs::fs_write_file_hex(&a)),
        T::fs_delete_file(a) => respond(out, fs::fs_delete_file(&a)),
        T::fs_delete_dir(a) => respond(out, fs::fs_delete_dir(&a)),
        T::fs_read_file_hex(a) => fs::fs_read_file_hex(&a, out),
        T::fs_read_text_file(a) => fs::fs_read_text_file(&a, out),
        T::fs_read_file_sha256_hash_json(a) => respond(out, fs::fs_read_file_sha256_hash_json(&a)),
        T::fs_demo_write_then_read(a) => respond(out, fs::fs_demo_write_then_read(&a)),
        T::fs_demo_write_random_data(a) => respond(out, fs::fs_demo_write_random_data(&a)),
        T::fs_benchmark_write_read(a) => respond(out, fs::fs_benchmark_write_read(&a)),
        T::fs_get_filesystem_stats_json(_) => respond(out, fs::fs_get_filesystem_stats_json()),
        T::fs_compress_file_with_heatshrink(a) => {
            respond(out, fs::fs_compress_file_with_heatshrink(&a))
        }
        T::fs_count_str_occurrences(a) => {
            respond(out, fs::fs_count_occurrences(a.path, a.needle.as_bytes()))
        }
        T::fs_find_nth_str_occurrence(a) => respond(
            out,
            fs::fs_find_nth_occurrence(a.path, a.needle.as_bytes(), a.n),
        ),
        T::fs_count_hex_occurrences(a) => {
            let mut buf = [0u8; 128];
            respond(
                out,
                parse_hex(a.needle, &mut buf).and_then(|n| fs::fs_count_occurrences(a.path, n)),
            )
        }
        T::fs_find_nth_hex_occurrence(a) => {
            let mut buf = [0u8; 128];
            respond(
                out,
                parse_hex(a.needle, &mut buf)
                    .and_then(|n| fs::fs_find_nth_occurrence(a.path, n, a.n)),
            )
        }

        // ---- I2C / UART ----
        T::scan_i2c_bus(a) => respond(out, hw::scan_i2c_bus(&a)),
        T::scan_i2c_bus_verbose(a) => respond(out, hw::scan_i2c_bus_verbose(&a)),
        T::uart_send_hex(a) => respond(out, hw::uart_send_hex(&a)),
        T::uart_send_str(a) => respond(out, hw::uart_send_str(&a)),
        T::uart_send_hex_get_response_hex(a) => hw::uart_send_hex_get_response_hex(&a, out).await,
        T::uart_get_last_rx_times_json(_) => respond(out, hw::uart_get_last_rx_times_json()),
        T::uart_get_errors_json(_) => respond(out, hw::uart_get_errors_json()),
        T::uart_set_baud_rate(a) => respond(out, hw::uart_set_baud_rate(&a).await),

        // ---- OBC hardware ----
        T::obc_read_temperature_complex(a) => {
            respond(out, hw::obc_read_temperature_complex(&a).await)
        }
        T::obc_read_temperature(_) => respond(out, hw::obc_read_temperature().await),
        T::obc_adc_read_vbat_voltage(_) => respond(out, hw::obc_adc_read_vbat_voltage()),
        T::obc_set_stm32_sysclk_to_hse(_) => respond(out, hw::obc_set_stm32_sysclk_to_hse()),

        // ---- MPI ----
        T::mpi_send_command_get_response_hex(a) => {
            mpi::mpi_send_command_get_response_hex(&a, out).await
        }
        T::mpi_demo_tx_to_mpi(_) => respond(out, mpi::mpi_demo_tx_to_mpi().await),
        T::mpi_set_transceiver_mode(a) => respond(out, mpi::mpi_set_transceiver_mode(&a)),
        T::mpi_enable_active_mode(a) => respond(out, mpi::mpi_enable_active_mode(&a).await),
        T::mpi_disable_active_mode(_) => respond(out, mpi::mpi_disable_active_mode().await),

        // ---- Antenna deployment ----
        T::ant_reset(a) => respond(out, antenna::ant_reset(&a)),
        T::ant_arm_antenna_system(a) => respond(out, antenna::ant_arm_antenna_system(&a)),
        T::ant_disarm_antenna_system(a) => respond(out, antenna::ant_disarm_antenna_system(&a)),
        T::ant_deploy_antenna(a) => respond(out, antenna::ant_deploy_antenna(&a)),
        T::ant_start_automated_antenna_deployment(a) => {
            respond(out, antenna::ant_start_automated_antenna_deployment(&a))
        }
        T::ant_deploy_antenna_with_override(a) => {
            respond(out, antenna::ant_deploy_antenna_with_override(&a))
        }
        T::ant_cancel_deployment_system_activation(a) => {
            respond(out, antenna::ant_cancel_deployment_system_activation(&a))
        }
        T::ant_measure_temp(a) => respond(out, antenna::ant_measure_temp(&a)),
        T::ant_report_deployment_status(a) => {
            respond(out, antenna::ant_report_deployment_status(&a))
        }
        T::ant_report_antenna_deployment_activation_count(a) => respond(
            out,
            antenna::ant_report_antenna_deployment_activation_count(&a),
        ),
        T::ant_report_antenna_deployment_activation_time(a) => respond(
            out,
            antenna::ant_report_antenna_deployment_activation_time(&a),
        ),

        // ---- ADCS ----
        T::adcs_ack(_) => respond(out, adcs::adcs_ack()),
        T::adcs_set_wheel_speed(a) => respond(out, adcs::adcs_set_wheel_speed(&a)),
        T::adcs_reset(_) => respond(out, adcs::adcs_reset()),
        T::adcs_identification(_) => respond(out, adcs::adcs_identification()),
        T::adcs_program_status(_) => respond(out, adcs::adcs_program_status()),
        T::adcs_communication_status(_) => respond(out, adcs::adcs_communication_status()),
        T::adcs_deploy_magnetometer(a) => respond(out, adcs::adcs_deploy_magnetometer(&a)),
        T::adcs_set_run_mode(a) => respond(out, adcs::adcs_set_run_mode(&a)),
        T::adcs_clear_errors(_) => respond(out, adcs::adcs_clear_errors()),
        T::adcs_attitude_control_mode(a) => respond(out, adcs::adcs_attitude_control_mode(&a)),
        T::adcs_attitude_estimation_mode(a) => {
            respond(out, adcs::adcs_attitude_estimation_mode(&a))
        }
        T::adcs_run_once(_) => respond(out, adcs::adcs_run_once()),
        T::adcs_set_magnetometer_mode(a) => respond(out, adcs::adcs_set_magnetometer_mode(&a)),
        T::adcs_set_magnetorquer_output(a) => respond(out, adcs::adcs_set_magnetorquer_output(&a)),
        T::adcs_save_config(_) => respond(out, adcs::adcs_save_config()),
        T::adcs_estimate_angular_rates(_) => respond(out, adcs::adcs_estimate_angular_rates()),
        T::adcs_get_llh_position(_) => respond(out, adcs::adcs_get_llh_position()),
        T::adcs_get_power_control(_) => respond(out, adcs::adcs_get_power_control()),
        T::adcs_set_power_control(a) => respond(out, adcs::adcs_set_power_control(&a)),
        T::adcs_enter_low_power_mode(a) => respond(out, adcs::adcs_enter_low_power_mode(&a)),
        T::adcs_track_sun(_) => respond(out, adcs::adcs_track_sun().await),
        T::adcs_set_magnetometer_config(a) => respond(out, adcs::adcs_set_magnetometer_config(&a)),
        T::adcs_bootloader_clear_errors(_) => respond(out, adcs::adcs_bootloader_clear_errors()),
        T::adcs_set_unix_time_save_mode(a) => respond(out, adcs::adcs_set_unix_time_save_mode(&a)),
        T::adcs_get_unix_time_save_mode(_) => respond(out, adcs::adcs_get_unix_time_save_mode()),
        T::adcs_set_sgp4_orbit_params(a) => respond(out, adcs::adcs_set_sgp4_orbit_params(&a)),
        T::adcs_get_sgp4_orbit_params(_) => respond(out, adcs::adcs_get_sgp4_orbit_params()),
        T::adcs_save_orbit_params(_) => respond(out, adcs::adcs_save_orbit_params()),
        T::adcs_rate_sensor_rates(_) => respond(out, adcs::adcs_rate_sensor_rates()),
        T::adcs_get_wheel_speed(_) => respond(out, adcs::adcs_get_wheel_speed()),
        T::adcs_get_magnetorquer_command(_) => respond(out, adcs::adcs_get_magnetorquer_command()),
        T::adcs_get_raw_magnetometer_values(_) => {
            respond(out, adcs::adcs_get_raw_magnetometer_values())
        }
        T::adcs_estimate_fine_angular_rates(_) => {
            respond(out, adcs::adcs_estimate_fine_angular_rates())
        }
        T::adcs_get_magnetometer_config(_) => respond(out, adcs::adcs_get_magnetometer_config()),
        T::adcs_get_commanded_attitude_angles(_) => {
            respond(out, adcs::adcs_get_commanded_attitude_angles())
        }
        T::adcs_set_commanded_attitude_angles(a) => {
            respond(out, adcs::adcs_set_commanded_attitude_angles(&a))
        }
        T::adcs_set_estimation_params(a) => respond(out, adcs::adcs_set_estimation_params(&a)),
        T::adcs_get_estimation_params(_) => respond(out, adcs::adcs_get_estimation_params()),
        T::adcs_set_augmented_sgp4_params(a) => {
            respond(out, adcs::adcs_set_augmented_sgp4_params(&a))
        }
        T::adcs_get_augmented_sgp4_params(_) => {
            respond(out, adcs::adcs_get_augmented_sgp4_params())
        }
        T::adcs_set_tracking_controller_target_reference(a) => {
            respond(out, adcs::adcs_set_tracking_controller_target_reference(&a))
        }
        T::adcs_get_tracking_controller_target_reference(_) => {
            respond(out, adcs::adcs_get_tracking_controller_target_reference())
        }
        T::adcs_set_rate_gyro_config(a) => respond(out, adcs::adcs_set_rate_gyro_config(&a)),
        T::adcs_get_rate_gyro_config(_) => respond(out, adcs::adcs_get_rate_gyro_config()),
        T::adcs_estimated_attitude_angles(_) => {
            respond(out, adcs::adcs_estimated_attitude_angles())
        }
        T::adcs_magnetic_field_vector(_) => respond(out, adcs::adcs_magnetic_field_vector()),
        T::adcs_fine_sun_vector(_) => respond(out, adcs::adcs_fine_sun_vector()),
        T::adcs_nadir_vector(_) => respond(out, adcs::adcs_nadir_vector()),
        T::adcs_commanded_wheel_speed(_) => respond(out, adcs::adcs_commanded_wheel_speed()),
        T::adcs_igrf_magnetic_field_vector(_) => {
            respond(out, adcs::adcs_igrf_magnetic_field_vector())
        }
        T::adcs_quaternion_error_vector(_) => respond(out, adcs::adcs_quaternion_error_vector()),
        T::adcs_estimated_gyro_bias(_) => respond(out, adcs::adcs_estimated_gyro_bias()),
        T::adcs_estimation_innovation_vector(_) => {
            respond(out, adcs::adcs_estimation_innovation_vector())
        }
        T::adcs_raw_cam1_sensor(_) => respond(out, adcs::adcs_raw_cam1_sensor()),
        T::adcs_raw_cam2_sensor(_) => respond(out, adcs::adcs_raw_cam2_sensor()),
        T::adcs_raw_coarse_sun_sensor_1_to_6(_) => {
            respond(out, adcs::adcs_raw_coarse_sun_sensor_1_to_6())
        }
        T::adcs_raw_coarse_sun_sensor_7_to_10(_) => {
            respond(out, adcs::adcs_raw_coarse_sun_sensor_7_to_10())
        }
        T::adcs_cubecontrol_current(_) => respond(out, adcs::adcs_cubecontrol_current()),
        T::adcs_measurements(_) => respond(out, adcs::adcs_measurements()),
        T::adcs_download_sd_file_by_index(a) => {
            respond(out, adcs::adcs_download_sd_file_by_index(&a).await)
        }
        T::adcs_download_sd_file_by_checksum(a) => {
            respond(out, adcs::adcs_download_sd_file_by_checksum(&a).await)
        }
        T::adcs_generic_command(a) => respond(out, adcs::adcs_generic_command(&a, false)),
        T::adcs_generic_bootloader_command(a) => respond(out, adcs::adcs_generic_command(&a, true)),
        T::adcs_generic_telemetry_request(a) => adcs::adcs_generic_telemetry_request(&a, out),
        T::adcs_acp_execution_state(_) => respond(out, adcs::adcs_acp_execution_state()),
        T::adcs_get_current_state_1(_) => respond(out, adcs::adcs_get_current_state_1()),
        T::adcs_save_image_to_sd(a) => respond(out, adcs::adcs_save_image_to_sd(&a)),
        T::adcs_request_commissioning_telemetry(a) => {
            respond(out, adcs::adcs_request_commissioning_telemetry(&a))
        }
        T::adcs_synchronize_unix_time(_) => respond(out, adcs::adcs_synchronize_unix_time()),
        T::adcs_get_current_unix_time(_) => respond(out, adcs::adcs_get_current_unix_time()),
        T::adcs_set_sd_log_config(a) => respond(out, adcs::adcs_set_sd_log_config(&a)),
        T::adcs_get_sd_log_config(a) => respond(out, adcs::adcs_get_sd_log_config(&a)),
        T::adcs_format_sd(_) => respond(out, adcs::adcs_format_sd()),
        T::adcs_download_index_file(a) => respond(out, adcs::adcs_download_index_file(&a).await),
        T::adcs_set_commissioning_modes(a) => {
            respond(out, adcs::adcs_set_commissioning_modes(&a).await)
        }
        T::adcs_erase_sd_file_by_index(a) => {
            respond(out, adcs::adcs_erase_sd_file_by_index(&a).await)
        }
        T::adcs_erase_sd_file_by_checksum(a) => {
            respond(out, adcs::adcs_erase_sd_file_by_checksum(&a).await)
        }
        T::adcs_exit_bootloader(_) => respond(out, adcs::adcs_exit_bootloader().await),
        T::adcs_convert_to_jpg_by_index(a) => {
            respond(out, adcs::adcs_convert_to_jpg_by_index(&a).await)
        }
        T::adcs_convert_to_jpg_by_checksum(a) => {
            respond(out, adcs::adcs_convert_to_jpg_by_checksum(&a).await)
        }
        T::adcs_get_wheel_currents(_) => respond(out, adcs::adcs_get_wheel_currents()),
        T::adcs_get_cubesense_currents(_) => respond(out, adcs::adcs_get_cubesense_currents()),
        T::adcs_get_misc_currents(_) => respond(out, adcs::adcs_get_misc_currents()),

        // ---- Comms ----
        T::comms_set_rf_switch_control_mode(a) => {
            respond(out, comms::comms_set_rf_switch_control_mode(&a))
        }
        T::comms_get_rf_switch_info(_) => respond(out, comms::comms_get_rf_switch_info().await),
        T::comms_bulk_file_downlink_start(a) => {
            respond(out, comms::comms_bulk_file_downlink_start(&a))
        }
        T::comms_bulk_file_downlink_pause(_) => {
            respond(out, comms::comms_bulk_file_downlink_pause())
        }
        T::comms_bulk_file_downlink_resume(_) => {
            respond(out, comms::comms_bulk_file_downlink_resume())
        }
        T::comms_bulk_uplink_open_file(a) => respond(out, comms::comms_bulk_uplink_open_file(&a)),
        T::comms_bulk_uplink_close_file(_) => respond(out, comms::comms_bulk_uplink_close_file()),
        T::comms_bulk_uplink_write_bytes_hex(a) | T::bulkup16(a) => {
            respond(out, comms::comms_bulk_uplink_write_bytes_hex(&a))
        }
        T::comms_bulk_uplink_write_bytes_base64(a) | T::bulkup64(a) => {
            respond(out, comms::comms_bulk_uplink_write_bytes_base64(&a))
        }
        T::comms_bulk_uplink_seek(a) => respond(out, comms::comms_bulk_uplink_seek(&a)),

        // ---- GNSS ----
        T::gnss_send_cmd_ascii(a) => gnss::gnss_send_cmd_ascii(&a, out).await,
        T::gnss_send_cmd_ascii_get_response_hex(a) => {
            gnss::gnss_send_cmd_ascii_get_response_hex(&a, out).await
        }
        T::gnss_enable_firehose_storage_mode(a) => {
            respond(out, gnss::gnss_enable_firehose_storage_mode(&a).await)
        }
        T::gnss_disable_firehose_storage_mode(_) => {
            respond(out, gnss::gnss_disable_firehose_storage_mode().await)
        }

        // ---- Camera ----
        T::camera_setup(_) => respond(out, payload::camera_setup().await),
        T::camera_test(_) => respond(out, payload::camera_test().await),
        T::camera_change_baud_rate(a) => respond(out, payload::camera_change_baud_rate(&a).await),
        T::camera_capture(a) => respond(out, payload::camera_capture(&a).await),

        // ---- Boom ----
        T::boom_deploy_timed(a) => respond(out, payload::boom_deploy_timed(&a).await),
        T::boom_self_check(_) => respond(out, payload::boom_self_check().await),

        // ---- Tasks / STM32 internal flash ----
        T::freetos_list_tasks_jsonl(_) => respond(out, stm32::freetos_list_tasks_jsonl()),
        T::stm32_internal_flash_get_option_bytes(_) => {
            respond(out, stm32::stm32_internal_flash_get_option_bytes())
        }
        T::stm32_internal_flash_get_active_flash_bank(_) => {
            respond(out, stm32::stm32_internal_flash_get_active_flash_bank())
        }
        T::stm32_internal_flash_read(a) => respond(out, stm32::stm32_internal_flash_read(&a)),
        T::stm32_internal_flash_write(a) => respond(out, stm32::stm32_internal_flash_write(&a)),
        T::stm32_internal_flash_page_erase(a) => {
            respond(out, stm32::stm32_internal_flash_page_erase(&a))
        }
        T::stm32_internal_flash_bank_erase(a) => {
            respond(out, stm32::stm32_internal_flash_bank_erase(&a))
        }
        T::stm32_internal_flash_set_active_flash_bank(a) => {
            respond(out, stm32::stm32_internal_flash_set_active_flash_bank(&a))
        }
        T::stm32_internal_flash_write_file_to_internal_flash(a) => respond(
            out,
            stm32::stm32_internal_flash_write_file_to_internal_flash(&a),
        ),
        T::stm32_internal_flash_calculate_sha256(a) => {
            respond(out, stm32::stm32_internal_flash_calculate_sha256(&a))
        }
        T::freertos_demo_stack_usage(a) => respond(out, stm32::freertos_demo_stack_usage(&a)),
    }
}
