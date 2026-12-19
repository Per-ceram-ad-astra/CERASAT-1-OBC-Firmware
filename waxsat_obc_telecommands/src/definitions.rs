//! The table of all telecommands: name, argument type, and readiness level.
//!
//! Order matters only for `available_telecommands` output.

use crate::args::adcs::*;
use crate::args::agenda::*;
use crate::args::comms::*;
use crate::args::config::*;
use crate::args::gnss::*;
use crate::args::log::*;
use crate::args::eps::*;
use crate::args::fs::*;
use crate::args::antenna::*;
use crate::args::hw::*;
use crate::args::mpi::*;
use crate::args::payload::*;
use crate::args::stm32::*;
use crate::args::system::*;
use crate::args::time::*;
use crate::{NoArgs, ParseError, ReadinessLevel, TelecommandDefinition, parse_json};

macro_rules! define_telecommands {
    ($( $name:ident ( $args:ty ) : $level:ident ; )*) => {
        /// A parsed telecommand, with its deserialized arguments.
        #[allow(non_camel_case_types)] // Variants match the telecommand names.
        #[derive(Debug)]
        pub enum Telecommand<'a> {
            $( $name($args), )*
        }

        pub static TELECOMMAND_DEFINITIONS: &[TelecommandDefinition] = &[
            $( TelecommandDefinition { name: stringify!($name), readiness_level: ReadinessLevel::$level }, )*
        ];

        impl<'a> Telecommand<'a> {
            /// Deserialize the arguments of the telecommand at `tcmd_idx`.
            ///
            /// # Errors
            /// `UnknownTelecommand` for a bad index; `InvalidArgsJson` for bad arguments.
            pub fn parse_args(tcmd_idx: usize, args_json: &'a str) -> Result<Self, ParseError> {
                let mut i = 0usize;
                $(
                    if tcmd_idx == i {
                        return Ok(Self::$name(parse_json::<$args>(args_json)?));
                    }
                    i += 1;
                )*
                let _ = i;
                Err(ParseError::UnknownTelecommand)
            }
        }
    };
}

define_telecommands! {
    // ---- System ----
    hello_world(NoArgs): ForOperation;
    obc_firmware_version(NoArgs): ForOperation;
    core_system_stats(NoArgs): ForOperation;
    get_all_system_thermal_info(NoArgs): ForOperation;
    available_telecommands(AvailableTelecommandsArgs): ForOperation;
    reboot(NoArgs): ForOperation;
    exec_blob_from_fs(ExecBlobFromFsArgs<'a>): ForRecoveryOrExpert;
    system_self_check_failures_as_json(NoArgs): ForOperation;
    system_self_check_as_json(NoArgs): ForOperation;
    obc_get_rbf_state(NoArgs): ForOperation;

    // ---- Testing ----
    echo_back_args(EchoBackArgs<'a>): ForOperation;
    echo_back_uint32_args(EchoBackUint32Args): ForOperation;
    run_all_unit_tests(NoArgs): ForOperation;
    demo_blocking_delay(DelayArgs): FlightTesting;
    demo_os_delay(DelayArgs): FlightTesting;

    // ---- Timekeeping ----
    get_system_time(NoArgs): ForOperation;
    set_system_time(SetSystemTimeArgs): ForOperation;
    set_system_time_approx(SetSystemTimeArgs): ForOperation;
    correct_system_time(CorrectSystemTimeArgs): ForOperation;
    set_obc_time_based_on_eps_time(NoArgs): ForOperation;
    set_obc_time_based_on_gnss_time(NoArgs): ForOperation;
    set_obc_time_based_on_gnss_pps(NoArgs): ForOperation;
    set_eps_time_based_on_obc_time(NoArgs): ForOperation;

    // ---- Configuration variables ----
    config_set_int_var(ConfigSetIntVarArgs<'a>): ForOperation;
    config_set_str_var(ConfigSetStrVarArgs<'a>): ForOperation;
    config_get_int_var_json(ConfigGetVarArgs<'a>): ForOperation;
    config_get_str_var_json(ConfigGetVarArgs<'a>): ForOperation;
    config_get_all_vars_jsonl(NoArgs): ForOperation;
    config_get_all_int_vars_json(NoArgs): ForOperation;

    // ---- EPS ----
    eps_watchdog(NoArgs): ForOperation;
    eps_system_reset(NoArgs): ForRecoveryOrExpert;
    eps_no_operation(NoArgs): ForOperation;
    eps_cancel_operation(NoArgs): ForOperation;
    eps_switch_to_mode(EpsSwitchToModeArgs<'a>): ForOperation;
    eps_set_channel_enabled(EpsSetChannelEnabledArgs<'a>): ForOperation;
    eps_get_system_status_json(NoArgs): ForOperation;
    eps_get_pdu_overcurrent_fault_state_json(NoArgs): ForOperation;
    eps_get_pbu_abf_placed_state_json(NoArgs): ForOperation;
    eps_get_pdu_data_for_channel_json(EpsChannelArgs<'a>): ForOperation;
    eps_get_pdu_housekeeping_data_eng_json(NoArgs): ForOperation;
    eps_get_pdu_active_channels_data_json(NoArgs): ForOperation;
    eps_get_pdu_active_channels_data_run_avg_json(NoArgs): ForOperation;
    eps_get_pdu_housekeeping_data_run_avg_json(NoArgs): ForOperation;
    eps_get_pbu_housekeeping_data_eng_json(NoArgs): ForOperation;
    eps_get_pbu_housekeeping_data_run_avg_json(NoArgs): ForOperation;
    eps_get_pcu_housekeeping_data_eng_json(NoArgs): ForOperation;
    eps_get_pcu_housekeeping_data_run_avg_json(NoArgs): ForOperation;
    eps_get_piu_housekeeping_data_eng_json(NoArgs): ForOperation;
    eps_get_piu_housekeeping_data_run_avg_json(NoArgs): ForOperation;
    eps_get_enabled_channels_json(NoArgs): ForOperation;
    eps_get_current_battery_percent(NoArgs): ForOperation;
    eps_power_management_set_current_threshold(EpsSetCurrentThresholdArgs<'a>): ForOperation;

    // ---- Logging ----
    log_set_sink_enabled_state(LogSinkStateArgs<'a>): ForOperation;
    log_set_system_file_logging_enabled_state(LogSystemStateArgs<'a>): ForOperation;
    log_report_all_sink_enabled_states(NoArgs): ForOperation;
    log_report_all_system_file_logging_states(NoArgs): ForOperation;
    log_set_sink_debugging_messages_state(LogSinkStateArgs<'a>): ForOperation;
    log_set_system_severity_mask(LogSystemSeverityMaskArgs<'a>): ForOperation;
    log_set_system_debugging_messages_state(LogSystemStateArgs<'a>): ForOperation;
    log_report_messages_from_memory(LogReportMessagesArgs): ForOperation;
    log_report_n_latest_messages_from_memory(LogReportNLatestArgs): ForOperation;

    // ---- Agenda ----
    agenda_fetch_json_grouped(NoArgs): ForOperation;
    agenda_fetch_logged_jsonl(NoArgs): ForOperation;
    agenda_delete_all(NoArgs): ForOperation;
    agenda_delete_by_tssent(AgendaDeleteByTssentArgs): ForOperation;
    agenda_delete_by_name(AgendaDeleteByNameArgs<'a>): ForOperation;
    agenda_enqueue_from_file(AgendaEnqueueFromFileArgs<'a>): ForOperation;

    // ---- Flash ----
    flash_activate_each_cs(NoArgs): FlightTesting;
    flash_each_is_reachable(NoArgs): ForOperation;
    flash_read_hex(FlashReadHexArgs): ForOperation;
    flash_write_hex(FlashWriteHexArgs<'a>): FlightTesting;
    flash_erase(FlashEraseArgs): FlightTesting;
    flash_benchmark_erase_write_read(FlashBenchmarkArgs): FlightTesting;
    flash_reset(FlashChipArgs): FlightTesting;
    flash_read_status_register(FlashChipArgs): ForOperation;
    flash_force_corrupt_filesystem(FlashChipArgs): HighRiskAndUnsafe;

    // ---- Filesystem ----
    fs_format_storage(NoArgs): ForRecoveryOrExpert;
    fs_mount(NoArgs): ForOperation;
    fs_unmount(NoArgs): ForOperation;
    fs_list_directory(FsListDirectoryArgs<'a>): ForOperation;
    fs_list_directory_json(FsListDirectoryArgs<'a>): ForOperation;
    fs_make_directory(FsPathArgs<'a>): ForOperation;
    fs_write_file_str(FsWriteFileStrArgs<'a>): ForOperation;
    fs_write_file_hex(FsWriteFileHexArgs<'a>): ForOperation;
    fs_delete_file(FsPathArgs<'a>): ForOperation;
    fs_delete_dir(FsPathArgs<'a>): ForOperation;
    fs_read_file_hex(FsReadFileArgs<'a>): ForOperation;
    fs_read_text_file(FsReadFileArgs<'a>): ForOperation;
    fs_read_file_sha256_hash_json(FsReadFileArgs<'a>): ForOperation;
    fs_demo_write_then_read(FsPathArgs<'a>): FlightTesting;
    fs_demo_write_random_data(FsDemoWriteRandomDataArgs<'a>): FlightTesting;
    fs_benchmark_write_read(FsBenchmarkArgs): FlightTesting;
    fs_get_filesystem_stats_json(NoArgs): ForOperation;
    fs_compress_file_with_heatshrink(FsCompressArgs<'a>): ForOperation;
    fs_count_str_occurrences(FsSearchArgs<'a>): ForOperation;
    fs_find_nth_str_occurrence(FsFindNthArgs<'a>): ForOperation;
    fs_count_hex_occurrences(FsSearchArgs<'a>): ForOperation;
    fs_find_nth_hex_occurrence(FsFindNthArgs<'a>): ForOperation;

    // ---- I2C / UART ----
    scan_i2c_bus(I2cBusArgs): ForOperation;
    scan_i2c_bus_verbose(I2cBusArgs): ForOperation;
    uart_send_hex(UartSendHexArgs<'a>): ForOperation;
    uart_send_str(UartSendStrArgs<'a>): ForOperation;
    uart_send_hex_get_response_hex(UartSendHexArgs<'a>): ForOperation;
    uart_get_last_rx_times_json(NoArgs): ForOperation;
    uart_get_errors_json(NoArgs): ForOperation;
    uart_set_baud_rate(UartSetBaudRateArgs<'a>): ForOperation;

    // ---- OBC hardware ----
    obc_read_temperature_complex(ObcReadTemperatureComplexArgs): ForOperation;
    obc_read_temperature(NoArgs): ForOperation;
    obc_adc_read_vbat_voltage(NoArgs): ForOperation;
    obc_set_stm32_sysclk_to_hse(NoArgs): ForOperation;

    // ---- MPI ----
    mpi_send_command_get_response_hex(MpiSendCommandArgs<'a>): ForOperation;
    mpi_demo_tx_to_mpi(NoArgs): GroundUsageOnly;
    mpi_set_transceiver_mode(MpiSetTransceiverModeArgs<'a>): ForOperation;
    mpi_enable_active_mode(MpiEnableActiveModeArgs<'a>): ForOperation;
    mpi_disable_active_mode(NoArgs): ForOperation;

    // ---- Antenna deployment ----
    ant_reset(AntBusArgs<'a>): ForOperation;
    ant_arm_antenna_system(AntBusArgs<'a>): ForOperation;
    ant_disarm_antenna_system(AntBusArgs<'a>): ForOperation;
    ant_deploy_antenna(AntDeployArgs<'a>): ForOperation;
    ant_start_automated_antenna_deployment(AntAutoDeployArgs<'a>): ForOperation;
    ant_deploy_antenna_with_override(AntDeployArgs<'a>): ForOperation;
    ant_cancel_deployment_system_activation(AntBusArgs<'a>): ForOperation;
    ant_measure_temp(AntBusArgs<'a>): ForOperation;
    ant_report_deployment_status(AntBusArgs<'a>): ForOperation;
    ant_report_antenna_deployment_activation_count(AntAntennaArgs<'a>): ForOperation;
    ant_report_antenna_deployment_activation_time(AntAntennaArgs<'a>): ForOperation;

    // ---- ADCS ----
    adcs_ack(NoArgs): ForOperation;
    adcs_set_wheel_speed(AdcsWheelSpeedArgs): ForOperation;
    adcs_reset(NoArgs): ForOperation;
    adcs_identification(NoArgs): ForOperation;
    adcs_program_status(NoArgs): ForOperation;
    adcs_communication_status(NoArgs): ForOperation;
    adcs_deploy_magnetometer(AdcsDeployMagnetometerArgs): ForOperation;
    adcs_set_run_mode(AdcsModeArgs): ForOperation;
    adcs_clear_errors(NoArgs): ForOperation;
    adcs_attitude_control_mode(AdcsAttitudeControlModeArgs): ForOperation;
    adcs_attitude_estimation_mode(AdcsModeArgs): ForOperation;
    adcs_run_once(NoArgs): ForOperation;
    adcs_set_magnetometer_mode(AdcsModeArgs): ForOperation;
    adcs_set_magnetorquer_output(AdcsXyzArgs): ForOperation;
    adcs_save_config(NoArgs): ForOperation;
    adcs_estimate_angular_rates(NoArgs): ForOperation;
    adcs_get_llh_position(NoArgs): ForOperation;
    adcs_get_power_control(NoArgs): ForOperation;
    adcs_set_power_control(AdcsSetPowerControlArgs): ForOperation;
    adcs_enter_low_power_mode(AdcsEnterLowPowerModeArgs): ForOperation;
    adcs_track_sun(NoArgs): ForOperation;
    adcs_set_magnetometer_config(AdcsSetMagnetometerConfigArgs): ForOperation;
    adcs_bootloader_clear_errors(NoArgs): ForOperation;
    adcs_set_unix_time_save_mode(AdcsSetUnixTimeSaveModeArgs): ForOperation;
    adcs_get_unix_time_save_mode(NoArgs): ForOperation;
    adcs_set_sgp4_orbit_params(AdcsSetSgp4OrbitParamsArgs): ForOperation;
    adcs_get_sgp4_orbit_params(NoArgs): ForOperation;
    adcs_save_orbit_params(NoArgs): ForOperation;
    adcs_rate_sensor_rates(NoArgs): ForOperation;
    adcs_get_wheel_speed(NoArgs): ForOperation;
    adcs_get_magnetorquer_command(NoArgs): ForOperation;
    adcs_get_raw_magnetometer_values(NoArgs): ForOperation;
    adcs_estimate_fine_angular_rates(NoArgs): ForOperation;
    adcs_get_magnetometer_config(NoArgs): ForOperation;
    adcs_get_commanded_attitude_angles(NoArgs): ForOperation;
    adcs_set_commanded_attitude_angles(AdcsXyzArgs): ForOperation;
    adcs_set_estimation_params(AdcsSetEstimationParamsArgs): ForOperation;
    adcs_get_estimation_params(NoArgs): ForOperation;
    adcs_set_augmented_sgp4_params(AdcsSetAugmentedSgp4ParamsArgs): ForOperation;
    adcs_get_augmented_sgp4_params(NoArgs): ForOperation;
    adcs_set_tracking_controller_target_reference(AdcsTrackingTargetArgs): ForOperation;
    adcs_get_tracking_controller_target_reference(NoArgs): ForOperation;
    adcs_set_rate_gyro_config(AdcsSetRateGyroConfigArgs): ForOperation;
    adcs_get_rate_gyro_config(NoArgs): ForOperation;
    adcs_estimated_attitude_angles(NoArgs): ForOperation;
    adcs_magnetic_field_vector(NoArgs): ForOperation;
    adcs_fine_sun_vector(NoArgs): ForOperation;
    adcs_nadir_vector(NoArgs): ForOperation;
    adcs_commanded_wheel_speed(NoArgs): ForOperation;
    adcs_igrf_magnetic_field_vector(NoArgs): ForOperation;
    adcs_quaternion_error_vector(NoArgs): ForOperation;
    adcs_estimated_gyro_bias(NoArgs): ForOperation;
    adcs_estimation_innovation_vector(NoArgs): ForOperation;
    adcs_raw_cam1_sensor(NoArgs): ForOperation;
    adcs_raw_cam2_sensor(NoArgs): ForOperation;
    adcs_raw_coarse_sun_sensor_1_to_6(NoArgs): ForOperation;
    adcs_raw_coarse_sun_sensor_7_to_10(NoArgs): ForOperation;
    adcs_cubecontrol_current(NoArgs): ForOperation;
    adcs_measurements(NoArgs): ForOperation;
    adcs_download_sd_file_by_index(AdcsFileIndexArgs): ForOperation;
    adcs_download_sd_file_by_checksum(AdcsFileChecksumArgs<'a>): ForOperation;
    adcs_generic_command(AdcsGenericCommandArgs<'a>): ForOperation;
    adcs_generic_bootloader_command(AdcsGenericCommandArgs<'a>): ForOperation;
    adcs_generic_telemetry_request(AdcsGenericTelemetryArgs): ForOperation;
    adcs_acp_execution_state(NoArgs): ForOperation;
    adcs_get_current_state_1(NoArgs): ForOperation;
    adcs_save_image_to_sd(AdcsSaveImageArgs): ForOperation;
    adcs_request_commissioning_telemetry(AdcsCommissioningTelemetryArgs): ForOperation;
    adcs_synchronize_unix_time(NoArgs): ForOperation;
    adcs_get_current_unix_time(NoArgs): ForOperation;
    adcs_set_sd_log_config(AdcsSetSdLogConfigArgs<'a>): ForOperation;
    adcs_get_sd_log_config(AdcsWhichLogArgs): ForOperation;
    adcs_format_sd(NoArgs): ForOperation;
    adcs_download_index_file(AdcsDownloadIndexFileArgs): ForOperation;
    adcs_set_commissioning_modes(AdcsSetCommissioningModesArgs): ForOperation;
    adcs_erase_sd_file_by_index(AdcsFileIndexArgs): ForOperation;
    adcs_erase_sd_file_by_checksum(AdcsFileChecksumArgs<'a>): ForOperation;
    adcs_exit_bootloader(NoArgs): ForOperation;
    adcs_convert_to_jpg_by_index(AdcsConvertToJpgByIndexArgs): ForOperation;
    adcs_convert_to_jpg_by_checksum(AdcsConvertToJpgByChecksumArgs<'a>): ForOperation;
    adcs_get_wheel_currents(NoArgs): ForOperation;
    adcs_get_cubesense_currents(NoArgs): ForOperation;
    adcs_get_misc_currents(NoArgs): ForOperation;

    // ---- Comms ----
    comms_set_rf_switch_control_mode(CommsSetRfSwitchControlModeArgs<'a>): FlightTesting;
    comms_get_rf_switch_info(NoArgs): ForOperation;
    comms_bulk_file_downlink_start(CommsBulkDownlinkStartArgs<'a>): ForOperation;
    comms_bulk_file_downlink_pause(NoArgs): ForOperation;
    comms_bulk_file_downlink_resume(NoArgs): ForOperation;
    comms_bulk_uplink_open_file(CommsBulkUplinkOpenArgs<'a>): ForOperation;
    comms_bulk_uplink_close_file(NoArgs): ForOperation;
    comms_bulk_uplink_write_bytes_hex(CommsBulkUplinkHexArgs<'a>): ForOperation;
    bulkup16(CommsBulkUplinkHexArgs<'a>): ForOperation;
    comms_bulk_uplink_write_bytes_base64(CommsBulkUplinkBase64Args<'a>): ForOperation;
    bulkup64(CommsBulkUplinkBase64Args<'a>): ForOperation;
    comms_bulk_uplink_seek(CommsBulkUplinkSeekArgs): ForOperation;

    // ---- GNSS ----
    gnss_send_cmd_ascii(GnssSendCmdArgs<'a>): ForOperation;
    gnss_send_cmd_ascii_get_response_hex(GnssSendCmdArgs<'a>): ForOperation;
    gnss_enable_firehose_storage_mode(GnssFirehoseArgs<'a>): ForOperation;
    gnss_disable_firehose_storage_mode(NoArgs): ForOperation;

    // ---- Camera ----
    camera_setup(NoArgs): ForOperation;
    camera_test(NoArgs): ForRecoveryOrExpert;
    camera_change_baud_rate(CameraChangeBaudRateArgs): ForRecoveryOrExpert;
    camera_capture(CameraCaptureArgs<'a>): ForOperation;

    // ---- Boom ----
    boom_deploy_timed(BoomDeployTimedArgs): ForRecoveryOrExpert;
    boom_self_check(NoArgs): ForOperation;

    // ---- Tasks (C: FreeRTOS) ----
    freetos_list_tasks_jsonl(NoArgs): ForOperation;
    freertos_demo_stack_usage(DemoStackUsageArgs): FlightTesting;

    // ---- STM32 internal flash ----
    stm32_internal_flash_read(Stm32FlashReadArgs): ForRecoveryOrExpert;
    stm32_internal_flash_write(Stm32FlashWriteArgs<'a>): HighRiskAndUnsafe;
    stm32_internal_flash_page_erase(Stm32FlashPageEraseArgs): HighRiskAndUnsafe;
    stm32_internal_flash_bank_erase(Stm32FlashBankArgs): HighRiskAndUnsafe;
    stm32_internal_flash_get_option_bytes(NoArgs): HighRiskAndUnsafe;
    stm32_internal_flash_get_active_flash_bank(NoArgs): HighRiskAndUnsafe;
    stm32_internal_flash_set_active_flash_bank(Stm32FlashBankArgs): HighRiskAndUnsafe;
    stm32_internal_flash_write_file_to_internal_flash(Stm32FlashWriteFileArgs<'a>): HighRiskAndUnsafe;
    stm32_internal_flash_calculate_sha256(Stm32FlashSha256Args): ForRecoveryOrExpert;
}
