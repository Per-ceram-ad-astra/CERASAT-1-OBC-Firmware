//! Radio downlink via the AX100 (I2C1), and packet builders.
//!
//! Port of `comms_drivers/ax100_tx.c` and `comms_drivers/comms_tx.c`.

use waxsat_obc_logic::comms_packets::{self, AX100_I2C_ADDR, DownlinkPacket};
use waxsat_obc_logic::config;
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;

use crate::i2c::{self, I2cError};
use crate::state::{self, OperationState};
use crate::uart;

/// Which RF-switch antenna is active (1 or 2). Set by the RF switch driver.
pub static ACTIVE_RF_SWITCH_ANTENNA: core::sync::atomic::AtomicU8 =
    core::sync::atomic::AtomicU8::new(1);

/// C: `AX100_downlink_bytes()`. Does nothing (successfully) until the antenna is deployed.
pub fn ax100_downlink_bytes(payload: &[u8]) -> Result<(), I2cError> {
    if payload.len() > comms_packets::AX100_DOWNLINK_MAX_BYTES {
        log_message!(
            LogSystem::UhfRadio,
            LogSeverity::Warning,
            LogSink::all_except(LogSink::UHF_RADIO),
            "AX100 downlink data length too long: {} > {}",
            payload.len(),
            comms_packets::AX100_DOWNLINK_MAX_BYTES
        );
    }
    let packet = DownlinkPacket::from_payload(payload);

    if config::AX100_enable_downlink_uart_logs.get() != 0 {
        let ant = ACTIVE_RF_SWITCH_ANTENNA.load(core::sync::atomic::Ordering::Relaxed);
        uart::debug_print_mixed_array(
            packet.as_bytes(),
            if ant == 1 {
                "AX100 Down [ANT1]"
            } else {
                "AX100 Down [ANT2]"
            },
        );
    }

    // Do not transmit until the antenna is deployed (set by the bootup operation FSM).
    if state::operation_state() != OperationState::NominalWithRadioTx {
        if config::AX100_enable_downlink_inhibited_uart_logs.get() != 0 {
            uart::debug_print("AX100 downlink inhibited because antenna not deployed.\n");
        }
        return Ok(());
    }

    let r = i2c::write(&i2c::I2C1, AX100_I2C_ADDR, packet.as_bytes());
    if let Err(e) = r {
        log_message!(
            LogSystem::UhfRadio,
            LogSeverity::Error,
            LogSink::all_except(LogSink::UHF_RADIO),
            "AX100 I2C transmit error: {:?}",
            e
        );
    }
    r
}

/// C: `COMMS_downlink_log_message()`; the `LOG_SINK_UHF_RADIO` sink.
pub fn downlink_log_message(msg: &str) {
    if ax100_downlink_bytes(&comms_packets::log_message_payload(msg)).is_err() {
        uart::debug_print("\nError sending log message to UHF radio\n");
    }
}

/// C: `COMMS_downlink_tcmd_response()`.
pub fn downlink_tcmd_response(
    ts_sent: u64,
    response_code: u8,
    duration_ms: u16,
    response: &[u8],
) -> Result<(), I2cError> {
    comms_packets::for_each_tcmd_response_payload(
        ts_sent,
        response_code,
        duration_ms,
        response,
        ax100_downlink_bytes,
    )
}

/// C: `COMMS_downlink_bulk_file_downlink()`.
pub fn downlink_bulk_file(file_offset: u32, data: &[u8]) -> Result<(), I2cError> {
    ax100_downlink_bytes(&comms_packets::bulk_file_downlink_payload(
        file_offset,
        data,
    ))
}

// ---------------------------------------------------------------- RF antenna switch

use core::sync::atomic::{AtomicU8, Ordering};

/// C: `COMMS_rf_switch_control_mode_enum_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RfSwitchMode {
    ToggleBeforeEveryBeacon = 0,
    ForceAnt1 = 1,
    ForceAnt2 = 2,
    UseAdcsNormal = 3,
    UseAdcsFlipped = 4,
}

impl RfSwitchMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::ToggleBeforeEveryBeacon => "TOGGLE_BEFORE_EVERY_BEACON",
            Self::ForceAnt1 => "FORCE_ANT1",
            Self::ForceAnt2 => "FORCE_ANT2",
            Self::UseAdcsNormal => "USE_ADCS_NORMAL",
            Self::UseAdcsFlipped => "USE_ADCS_FLIPPED",
        }
    }

    /// C: `COMMS_rf_switch_control_mode_enum_from_string()` (case-insensitive, with aliases).
    pub fn from_str(s: &str) -> Option<Self> {
        let any = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(s));
        if any(&[
            "TOGGLE_BEFORE_EVERY_BEACON",
            "before_every_beacon",
            "before_beacon",
            "TOGGLE_BEFORE_BEACON",
            "TOGGLE",
            "0",
            "DEFAULT",
        ]) {
            Some(Self::ToggleBeforeEveryBeacon)
        } else if any(&[
            "FORCE_ANT1",
            "FORCE_ANT_1",
            "ANT1",
            "ANT_1",
            "ANTENNA_1",
            "ANTENNA1",
            "1",
        ]) {
            Some(Self::ForceAnt1)
        } else if any(&[
            "FORCE_ANT2",
            "FORCE_ANT_2",
            "ANT2",
            "ANT_2",
            "ANTENNA_2",
            "ANTENNA2",
            "2",
        ]) {
            Some(Self::ForceAnt2)
        } else if any(&["USE_ADCS_NORMAL", "USE_ADCS", "ADCS", "ADCS_NORMAL"]) {
            Some(Self::UseAdcsNormal)
        } else if any(&[
            "USE_ADCS_FLIPPED",
            "USE_ADCS_FLIP",
            "ADCS_FLIPPED",
            "ADCS_FLIP",
        ]) {
            Some(Self::UseAdcsFlipped)
        } else {
            None
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ForceAnt1,
            2 => Self::ForceAnt2,
            3 => Self::UseAdcsNormal,
            4 => Self::UseAdcsFlipped,
            _ => Self::ToggleBeforeEveryBeacon,
        }
    }
}

static RF_SWITCH_MODE: AtomicU8 = AtomicU8::new(RfSwitchMode::ToggleBeforeEveryBeacon as u8);

pub fn rf_switch_mode() -> RfSwitchMode {
    RfSwitchMode::from_u8(RF_SWITCH_MODE.load(Ordering::Relaxed))
}
pub fn set_rf_switch_mode(m: RfSwitchMode) {
    RF_SWITCH_MODE.store(m as u8, Ordering::Relaxed);
}
pub fn active_rf_switch_antenna() -> u8 {
    ACTIVE_RF_SWITCH_ANTENNA.load(Ordering::Relaxed)
}

/// C: `COMMS_set_rf_switch_state()`. Antenna 1 = UHF_CTRL low, 2 = high.
pub fn set_rf_switch_state(antenna: u8) {
    if antenna != 1 && antenna != 2 {
        log_message!(
            LogSystem::UhfRadio,
            LogSeverity::Error,
            LogSink::ALL,
            "Invalid antenna number {}. Must be 1 or 2.",
            antenna
        );
        return;
    }
    crate::gpio::with(|p| p.uhf_ctrl.set_level((antenna == 2).into()));
    let old = ACTIVE_RF_SWITCH_ANTENNA.swap(antenna, Ordering::Relaxed);
    if old != antenna {
        log_message!(
            LogSystem::UhfRadio,
            LogSeverity::Debug,
            LogSink::ALL,
            "Dipole switch changed to ANT{}",
            antenna
        );
    }
}

pub fn toggle_rf_switch_state() {
    set_rf_switch_state(if active_rf_switch_antenna() == 1 {
        2
    } else {
        1
    });
}

/// C: `COMMS_find_optimal_antenna_using_adcs()`. 1 or 2, or 0 on error.
pub async fn find_optimal_antenna_using_adcs() -> u8 {
    let Ok(angles) = crate::adcs::get_estimated_attitude_angles() else {
        return 0;
    };
    let roll = angles.estimated_roll_angle_mdeg;
    let roll = if roll < 0 { roll + 360_000 } else { roll };
    if roll > 360_000 {
        return 0;
    }
    if !(45_000..=315_000).contains(&roll) || (135_001..225_000).contains(&roll) {
        2
    } else {
        1
    }
}

// ---------------------------------------------------------------- beacon

/// C: `COMMS_fill_beacon_basic_packet()`.
pub async fn fill_beacon_basic() -> comms_packets::BeaconBasic {
    use waxsat_obc_logic::timekeeping;
    let up = timekeeping::uptime_ms();
    let mut b = comms_packets::BeaconBasic {
        active_rf_switch_antenna: active_rf_switch_antenna(),
        active_rf_switch_control_mode: rf_switch_mode() as u8,
        uptime_ms: up,
        duration_since_last_uplink_ms: up.wrapping_sub(state::get(
            &state::AX100_UPTIME_AT_LAST_RECEIVED_KISS_TCMD_MS,
        )),
        unix_epoch_time_ms: timekeeping::get_current_unix_epoch_time_ms(),
        last_time_sync_source_enum: timekeeping::last_sync_source() as u8,
        is_fs_mounted: u8::from(crate::fs::is_mounted()),
        total_beacon_count_since_boot: state::get(&state::COMMS_TOTAL_BEACON_COUNT_SINCE_BOOT),
        reboot_reason: crate::obc::get_reset_cause() as u8,
        operation_state: state::operation_state() as u8,
        rbf_pin_state: crate::obc::get_rbf_state() as u8,
        mpi_rx_mode_enum: crate::mpi::rx_mode() as u8,
        mpi_transceiver_state_enum: crate::mpi::transceiver_state() as u8,
        mpi_last_reason_for_stopping_enum: crate::mpi::last_stop_reason() as u8,
        gnss_uart_interrupt_enabled: u8::from(crate::gnss::is_rx_enabled()),
        gnss_rx_mode_enum: crate::gnss::rx_mode() as u8,
        friendly_message: config::COMMS_beacon_friendly_message_str.get(),
        ..Default::default()
    };
    crate::executor::with_agenda(|a| {
        b.total_tcmd_queued_count = a.total_tcmd_queued_count as u16;
        b.pending_queued_tcmd_count = a.used_slots_count() as u16;
    });
    b.obc_temperature_cc = crate::obc::temp_get_temperature_cc().await;
    if let Ok(s) = crate::eps::get_system_status().await {
        b.eps_mode_enum = s.mode;
        b.eps_reset_cause_enum = s.reset_cause;
        b.eps_uptime_sec = s.uptime_sec;
        b.eps_error_code = s.error_code;
    }
    if let Ok(p) = crate::eps::get_pbu_housekeeping(false).await {
        let pack = &p.battery_pack_info_each_pack[0];
        b.eps_battery_voltage_mv = pack.vip_bp_input.voltage_mv as u16;
        b.eps_battery_percent = waxsat_obc_logic::eps::battery_voltage_to_percent(pack) as u8;
        b.eps_battery_temperature_0_cc = pack.battery_temperature_each_sensor_cc[0];
        b.eps_battery_temperature_1_cc = pack.battery_temperature_each_sensor_cc[1];
    }
    if let Ok(p) = crate::eps::get_pdu_housekeeping(false).await {
        b.eps_enabled_channels_bitfield = p.channels_on_bitfield();
    }
    if let Ok(p) = crate::eps::get_pcu_housekeeping(false).await {
        b.eps_total_pcu_power_input_cw = p.total_power_input_cw();
        b.eps_total_pcu_power_output_cw = p.total_power_output_cw();
    }
    if let Ok(p) = crate::eps::get_pcu_housekeeping(true).await {
        b.eps_total_avg_pcu_power_input_cw = p.total_power_input_cw();
        b.eps_total_avg_pcu_power_output_cw = p.total_power_output_cw();
    }
    if let Ok(f) = crate::eps::get_pdu_overcurrent_fault_state().await {
        b.eps_total_fault_count = f.total_fault_count() as i32;
    }
    b
}

/// Build and downlink one basic beacon, counting it.
pub async fn send_beacon() -> Result<(), I2cError> {
    let beacon = fill_beacon_basic().await;
    let r = ax100_downlink_bytes(&beacon.pack());
    state::COMMS_TOTAL_BEACON_COUNT_SINCE_BOOT.fetch_add(1, Ordering::Relaxed);
    r
}

// ---------------------------------------------------------------- bulk file downlink

use waxsat_obc_logic::littlefs::{LFS_MAX_PATH_LENGTH, LfsError};

use crate::shared::Shared;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkDownlinkState {
    Idle,
    Downlinking,
    Paused,
}

pub struct BulkDownlink {
    pub state: BulkDownlinkState,
    pub file_path: heapless::String<LFS_MAX_PATH_LENGTH>,
    pub absolute_start_offset: u32,
    pub next_start_offset: u32,
    pub total_bytes: u32,
    pub bytes_downlinked: u32,
    pub next_seq_num: u16,
    pub total_seq_num: u16,
}

pub static BULK_DOWNLINK: Shared<BulkDownlink> = Shared::new(BulkDownlink {
    state: BulkDownlinkState::Idle,
    file_path: heapless::String::new(),
    absolute_start_offset: 0,
    next_start_offset: 0,
    total_bytes: 0,
    bytes_downlinked: 0,
    next_seq_num: 0,
    total_seq_num: 0,
});

const BULK_DOWNLINK_MAX_TOTAL_BYTES: u32 = 1_000_000;

/// C: `COMMS_bulk_file_downlink_start()`. Errors are LFS errors, or `Err(None)` for an offset
/// past the end of the file (C: 3).
pub fn bulk_file_downlink_start(
    path: &str,
    start_offset: u32,
    max_bytes: u32,
) -> Result<(), Option<LfsError>> {
    let size = crate::fs::with(|fs| fs.file_size(path)).map_err(|e| {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Error,
            LogSink::all_except(LogSink::FILE),
            "COMMS_bulk_file_downlink_start: open/size -> {}",
            e
        );
        Some(e)
    })?;
    if start_offset >= size {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Error,
            LogSink::all_except(LogSink::FILE),
            "COMMS_bulk_file_downlink_start: start_offset {} bytes >= file size {} bytes",
            start_offset,
            size
        );
        return Err(None);
    }
    let max_bytes = match max_bytes {
        0 => BULK_DOWNLINK_MAX_TOTAL_BYTES,
        m => m.min(BULK_DOWNLINK_MAX_TOTAL_BYTES),
    }
    .min(size - start_offset);
    let per = comms_packets::BULK_FILE_DOWNLINK_MAX_DATA_BYTES_PER_PACKET as u32;
    BULK_DOWNLINK.try_with(|d| {
        d.file_path.clear();
        let _ = d.file_path.push_str(path);
        d.absolute_start_offset = start_offset;
        d.next_start_offset = start_offset;
        d.total_bytes = max_bytes;
        d.bytes_downlinked = 0;
        d.next_seq_num = 1;
        d.total_seq_num = max_bytes.div_ceil(per) as u16;
        d.state = BulkDownlinkState::Downlinking;
    });
    Ok(())
}

pub fn bulk_file_downlink_pause() -> Result<(), ()> {
    BULK_DOWNLINK
        .try_with(|d| {
            if d.state == BulkDownlinkState::Idle {
                return Err(());
            }
            d.state = BulkDownlinkState::Paused;
            Ok(())
        })
        .unwrap_or(Err(()))
}

pub fn bulk_file_downlink_resume() -> Result<(), ()> {
    BULK_DOWNLINK
        .try_with(|d| {
            if d.state != BulkDownlinkState::Paused {
                return Err(());
            }
            d.state = BulkDownlinkState::Downlinking;
            Ok(())
        })
        .unwrap_or(Err(()))
}

/// Send the next bulk downlink packet (C: `do_bulk_downlink_task_action()`).
fn bulk_downlink_step() {
    let mut data = [0u8; comms_packets::BULK_FILE_DOWNLINK_MAX_DATA_BYTES_PER_PACKET];
    BULK_DOWNLINK.try_with(|d| {
        if d.state != BulkDownlinkState::Downlinking {
            return;
        }
        let count = (d.total_bytes - d.bytes_downlinked).min(data.len() as u32) as usize;
        if let Err(e) = crate::fs::with(|fs| {
            fs.read_file(&d.file_path, d.next_start_offset, &mut data[..count])
        }) {
            log_message!(
                LogSystem::Lfs,
                LogSeverity::Error,
                LogSink::all_except(LogSink::FILE),
                "lfs_read(byte_count={}) -> read_result={}",
                count,
                e
            );
            return;
        }
        if let Err(e) = downlink_bulk_file(d.next_start_offset, &data[..count]) {
            log_message!(
                LogSystem::Lfs,
                LogSeverity::Error,
                LogSink::all_except(LogSink::FILE),
                "COMMS_TX_send_bytes(byte_count={}) -> {:?}",
                count,
                e
            );
            return;
        }
        d.bytes_downlinked += count as u32;
        d.next_seq_num += 1;
        d.next_start_offset += count as u32;
        if d.bytes_downlinked == d.total_bytes {
            d.state = BulkDownlinkState::Idle;
            log_message!(
                LogSystem::Lfs,
                LogSeverity::Normal,
                LogSink::all_except(LogSink::FILE),
                "Bulk downlink complete. {} bytes ({} packets) downlinked. File: {}",
                d.bytes_downlinked,
                d.total_seq_num,
                d.file_path
            );
        }
    });
}

/// C: `TASK_bulk_downlink`.
#[embassy_executor::task]
pub async fn bulk_downlink_task() {
    use embassy_time::Timer;
    loop {
        let downlinking = BULK_DOWNLINK
            .try_with(|d| d.state == BulkDownlinkState::Downlinking)
            .unwrap_or(false);
        if !downlinking {
            Timer::after_millis(500).await;
            continue;
        }
        bulk_downlink_step();
        match config::COMMS_bulk_downlink_delay_per_packet_ms.get() {
            0 => embassy_futures::yield_now().await,
            ms => Timer::after_millis(u64::from(ms)).await,
        }
    }
}

// ---------------------------------------------------------------- bulk file uplink

/// The open uplink file: path and write position. (The C kept an open LFS handle; this writes
/// at the tracked position instead, which is the same thing for a single writer.)
pub struct BulkUplink {
    pub file_path: heapless::String<LFS_MAX_PATH_LENGTH>,
    pub position: u32,
    pub open: bool,
}

pub static BULK_UPLINK: Shared<BulkUplink> = Shared::new(BulkUplink {
    file_path: heapless::String::new(),
    position: 0,
    open: false,
});

/// C: `COMMS_bulk_file_uplink_open_file()`. `Err(None)` if a file is already open.
pub fn bulk_file_uplink_open_file(path: &str, truncate: bool) -> Result<(), Option<LfsError>> {
    if BULK_UPLINK.try_with(|u| u.open).unwrap_or(true) {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Error,
            LogSink::all_except(LogSink::FILE),
            "bulk_uplink_open_file: a file is already open!"
        );
        return Err(None);
    }
    let position = crate::fs::with(|fs| {
        if truncate {
            fs.write_file(path, &[])?;
            Ok(0)
        } else {
            fs.with_file(
                path,
                waxsat_obc_logic::littlefs::OpenFlags::WRITE
                    | waxsat_obc_logic::littlefs::OpenFlags::CREATE,
                |f| f.size(),
            )
        }
    })
    .map_err(|e| {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Error,
            LogSink::all_except(LogSink::FILE),
            "bulk_uplink_open_file: lfs_file_open() -> {}",
            e
        );
        Some(e)
    })?;
    BULK_UPLINK.try_with(|u| {
        u.file_path.clear();
        let _ = u.file_path.push_str(path);
        u.position = position;
        u.open = true;
    });
    log_message!(
        LogSystem::Lfs,
        LogSeverity::Normal,
        LogSink::all_except(LogSink::FILE),
        "Bulk uplink opened file '{}'",
        path
    );
    Ok(())
}

/// C: `COMMS_bulk_file_uplink_write_bytes()`. `Err(None)` if no file is open.
pub fn bulk_file_uplink_write_bytes(data: &[u8]) -> Result<(), Option<LfsError>> {
    BULK_UPLINK
        .try_with(|u| {
            if !u.open {
                return Err(None);
            }
            crate::fs::with(|fs| fs.write_file_with_offset(&u.file_path, u.position, data))
                .map_err(|e| {
                    log_message!(
                        LogSystem::Lfs,
                        LogSeverity::Error,
                        LogSink::all_except(LogSink::FILE),
                        "bulk_uplink_write_bytes: lfs_file_write() -> {}",
                        e
                    );
                    Some(e)
                })?;
            u.position += data.len() as u32;
            Ok(())
        })
        .unwrap_or(Err(None))
}

/// C: `COMMS_bulk_file_uplink_seek()`. `Err(())` if no file is open.
pub fn bulk_file_uplink_seek(position: u32) -> Result<(), ()> {
    BULK_UPLINK
        .try_with(|u| {
            if !u.open {
                return Err(());
            }
            u.position = position;
            Ok(())
        })
        .unwrap_or(Err(()))
}

/// C: `COMMS_bulk_file_uplink_close_file()`. `Err(())` if no file is open.
pub fn bulk_file_uplink_close_file() -> Result<(), ()> {
    BULK_UPLINK
        .try_with(|u| {
            if !u.open {
                log_message!(
                    LogSystem::Lfs,
                    LogSeverity::Warning,
                    LogSink::all_except(LogSink::FILE),
                    "bulk_uplink_close_file: no file is open"
                );
                return Err(());
            }
            u.open = false;
            Ok(())
        })
        .unwrap_or(Err(()))
}
