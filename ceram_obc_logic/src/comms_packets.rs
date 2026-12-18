//! Downlink packet formats (little-endian, packed), and the CSP header.
//!
//! Port of `comms_drivers/comms_tx.{c,h}`, `ax100_tx.c` (header) and `beacon.c` (layout).

/// Max bytes per downlink packet, excluding the 4-byte CSP header.
pub const AX100_DOWNLINK_MAX_BYTES: usize = 200;
pub const AX100_CSP_HEADER_LENGTH_BYTES: usize = 4;
pub const AX100_I2C_ADDR: u8 = 0x05;

pub const LOG_MESSAGE_MAX_DATA_BYTES_PER_PACKET: usize = AX100_DOWNLINK_MAX_BYTES - 1;
pub const TCMD_RESPONSE_MAX_DATA_BYTES_PER_PACKET: usize = AX100_DOWNLINK_MAX_BYTES - 1 - 8 - 1 - 2 - 1 - 1;
pub const BULK_FILE_DOWNLINK_MAX_DATA_BYTES_PER_PACKET: usize = AX100_DOWNLINK_MAX_BYTES - 1 - 4;

/// First byte (after the CSP header) of each downlink packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketType {
    BeaconBasic = 0x01,
    BeaconPeripheral = 0x02,
    LogMessage = 0x03,
    TcmdResponse = 0x04,
    BulkFileDownlink = 0x10,
    BeaconExtended = 0x20,
    BeaconExtendedV5Plus = 0x21,
    GnssBestxyzbSample = 0x30,
}

/// The CSP header: priority 3, src addr 1, dst addr 10, dst port 10, src port 10, no flags.
#[must_use]
pub const fn csp_header() -> [u8; 4] {
    let h: u32 = (3 << 30) | (1 << 25) | (10 << 20) | (10 << 14) | (10 << 8);
    h.to_be_bytes()
}

/// A downlink packet including the CSP header.
#[derive(Clone)]
pub struct DownlinkPacket {
    buf: [u8; AX100_DOWNLINK_MAX_BYTES + AX100_CSP_HEADER_LENGTH_BYTES],
    len: usize,
}

impl DownlinkPacket {
    /// Build from payload bytes (truncated to `AX100_DOWNLINK_MAX_BYTES`, as in C).
    #[must_use]
    pub fn from_payload(payload: &[u8]) -> Self {
        let n = payload.len().min(AX100_DOWNLINK_MAX_BYTES);
        let mut buf = [0u8; AX100_DOWNLINK_MAX_BYTES + AX100_CSP_HEADER_LENGTH_BYTES];
        buf[..4].copy_from_slice(&csp_header());
        buf[4..4 + n].copy_from_slice(&payload[..n]);
        Self { buf, len: 4 + n }
    }
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

/// Little-endian packed writer.
pub struct PackedWriter<'a> {
    buf: &'a mut [u8],
    pub pos: usize,
}

impl<'a> PackedWriter<'a> {
    pub const fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.buf[self.pos..self.pos + b.len()].copy_from_slice(b);
        self.pos += b.len();
        self
    }
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.bytes(&[v])
    }
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }
    pub fn i16(&mut self, v: i16) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }
}

/// Log message packet payload (type + up to 199 bytes of text).
#[must_use]
pub fn log_message_payload(msg: &str) -> heapless::Vec<u8, AX100_DOWNLINK_MAX_BYTES> {
    let mut v = heapless::Vec::new();
    let _ = v.push(PacketType::LogMessage as u8);
    let n = msg.len().min(LOG_MESSAGE_MAX_DATA_BYTES_PER_PACKET);
    let _ = v.extend_from_slice(&msg.as_bytes()[..n]);
    v
}

/// Split a telecommand response into packet payloads, calling `send` for each.
/// Stops at, and returns, the first error.
///
/// # Errors
/// Propagates the first error returned by `send`.
pub fn for_each_tcmd_response_payload<E>(
    ts_sent: u64,
    response_code: u8,
    duration_ms: u16,
    response: &[u8],
    mut send: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<(), E> {
    #[allow(clippy::cast_possible_truncation)]
    let max_seq = response.len().div_ceil(TCMD_RESPONSE_MAX_DATA_BYTES_PER_PACKET) as u8;
    for (i, chunk) in response.chunks(TCMD_RESPONSE_MAX_DATA_BYTES_PER_PACKET).enumerate() {
        let mut buf = [0u8; AX100_DOWNLINK_MAX_BYTES];
        let mut w = PackedWriter::new(&mut buf);
        #[allow(clippy::cast_possible_truncation)]
        w.u8(PacketType::TcmdResponse as u8)
            .u64(ts_sent)
            .u8(response_code)
            .u16(duration_ms)
            .u8((i + 1) as u8)
            .u8(max_seq)
            .bytes(chunk);
        let n = w.pos;
        send(&buf[..n])?;
    }
    Ok(())
}

/// Bulk file downlink packet payload.
#[must_use]
pub fn bulk_file_downlink_payload(file_offset: u32, data: &[u8]) -> heapless::Vec<u8, AX100_DOWNLINK_MAX_BYTES> {
    let mut v = heapless::Vec::new();
    let _ = v.push(PacketType::BulkFileDownlink as u8);
    let _ = v.extend_from_slice(&file_offset.to_le_bytes());
    let n = data.len().min(BULK_FILE_DOWNLINK_MAX_DATA_BYTES_PER_PACKET);
    let _ = v.extend_from_slice(&data[..n]);
    v
}

pub const BEACON_FRIENDLY_MESSAGE_SIZE: usize = 42;

/// The basic beacon (C: `COMMS_beacon_basic_packet_t`). Defaults are the "EPS error" placeholders.
#[derive(Clone, Debug)]
pub struct BeaconBasic {
    pub satellite_name: [u8; 4],
    pub active_rf_switch_antenna: u8,
    pub active_rf_switch_control_mode: u8,
    pub uptime_ms: u32,
    pub duration_since_last_uplink_ms: u32,
    pub unix_epoch_time_ms: u64,
    pub last_time_sync_source_enum: u8,
    pub is_fs_mounted: u8,
    pub total_tcmd_queued_count: u16,
    pub pending_queued_tcmd_count: u16,
    pub total_beacon_count_since_boot: u32,
    pub eps_mode_enum: u8,
    pub eps_reset_cause_enum: u8,
    pub eps_uptime_sec: u32,
    pub eps_error_code: u16,
    pub eps_battery_voltage_mv: u16,
    pub eps_battery_percent: u8,
    pub eps_battery_temperature_0_cc: i16,
    pub eps_battery_temperature_1_cc: i16,
    pub eps_total_fault_count: i32,
    pub eps_enabled_channels_bitfield: u32,
    pub eps_total_pcu_power_input_cw: i32,
    pub eps_total_pcu_power_output_cw: i32,
    pub eps_total_avg_pcu_power_input_cw: i32,
    pub eps_total_avg_pcu_power_output_cw: i32,
    pub obc_temperature_cc: i32,
    pub reboot_reason: u8,
    pub operation_state: u8,
    pub rbf_pin_state: u8,
    pub mpi_rx_mode_enum: u8,
    pub mpi_transceiver_state_enum: u8,
    pub mpi_last_reason_for_stopping_enum: u8,
    pub gnss_uart_interrupt_enabled: u8,
    pub gnss_rx_mode_enum: u8,
    pub friendly_message: heapless::String<{ BEACON_FRIENDLY_MESSAGE_SIZE - 1 }>,
}

impl Default for BeaconBasic {
    fn default() -> Self {
        Self {
            satellite_name: *b"CER1",
            active_rf_switch_antenna: 0,
            active_rf_switch_control_mode: 0,
            uptime_ms: 0,
            duration_since_last_uplink_ms: 0,
            unix_epoch_time_ms: 0,
            last_time_sync_source_enum: 0,
            is_fs_mounted: 0,
            total_tcmd_queued_count: 0,
            pending_queued_tcmd_count: 0,
            total_beacon_count_since_boot: 0,
            eps_mode_enum: 255,
            eps_reset_cause_enum: 255,
            eps_uptime_sec: 9999,
            eps_error_code: 9999,
            eps_battery_voltage_mv: 0,
            eps_battery_percent: 0,
            eps_battery_temperature_0_cc: -9999,
            eps_battery_temperature_1_cc: -9999,
            eps_total_fault_count: -1,
            eps_enabled_channels_bitfield: 0,
            eps_total_pcu_power_input_cw: -99999,
            eps_total_pcu_power_output_cw: -99999,
            eps_total_avg_pcu_power_input_cw: -99999,
            eps_total_avg_pcu_power_output_cw: -99999,
            obc_temperature_cc: 0,
            reboot_reason: 0,
            operation_state: 0,
            rbf_pin_state: 0,
            mpi_rx_mode_enum: 0,
            mpi_transceiver_state_enum: 0,
            mpi_last_reason_for_stopping_enum: 0,
            gnss_uart_interrupt_enabled: 0,
            gnss_rx_mode_enum: 0,
            friendly_message: heapless::String::new(),
        }
    }
}

/// Size of the packed beacon (C: `sizeof(COMMS_beacon_basic_packet_t)`).
pub const BEACON_BASIC_PACKET_SIZE: usize = 1 + 4 + 1 + 1 + 4 + 4 + 8 + 1 + 1 + 2 + 2 + 4 + 1 + 1 + 4 + 2 + 2 + 1 + 2 + 2
    + 4 + 4 + 4 + 4 + 4 + 4 + 4 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + BEACON_FRIENDLY_MESSAGE_SIZE + 4;

impl BeaconBasic {
    #[must_use]
    pub fn pack(&self) -> [u8; BEACON_BASIC_PACKET_SIZE] {
        let mut buf = [0u8; BEACON_BASIC_PACKET_SIZE];
        let mut msg = [0u8; BEACON_FRIENDLY_MESSAGE_SIZE];
        msg[..self.friendly_message.len()].copy_from_slice(self.friendly_message.as_bytes());
        let mut w = PackedWriter::new(&mut buf);
        w.u8(PacketType::BeaconBasic as u8)
            .bytes(&self.satellite_name)
            .u8(self.active_rf_switch_antenna)
            .u8(self.active_rf_switch_control_mode)
            .u32(self.uptime_ms)
            .u32(self.duration_since_last_uplink_ms)
            .u64(self.unix_epoch_time_ms)
            .u8(self.last_time_sync_source_enum)
            .u8(self.is_fs_mounted)
            .u16(self.total_tcmd_queued_count)
            .u16(self.pending_queued_tcmd_count)
            .u32(self.total_beacon_count_since_boot)
            .u8(self.eps_mode_enum)
            .u8(self.eps_reset_cause_enum)
            .u32(self.eps_uptime_sec)
            .u16(self.eps_error_code)
            .u16(self.eps_battery_voltage_mv)
            .u8(self.eps_battery_percent)
            .i16(self.eps_battery_temperature_0_cc)
            .i16(self.eps_battery_temperature_1_cc)
            .i32(self.eps_total_fault_count)
            .u32(self.eps_enabled_channels_bitfield)
            .i32(self.eps_total_pcu_power_input_cw)
            .i32(self.eps_total_pcu_power_output_cw)
            .i32(self.eps_total_avg_pcu_power_input_cw)
            .i32(self.eps_total_avg_pcu_power_output_cw)
            .i32(self.obc_temperature_cc)
            .u8(self.reboot_reason)
            .u8(self.operation_state)
            .u8(self.rbf_pin_state)
            .u8(self.mpi_rx_mode_enum)
            .u8(self.mpi_transceiver_state_enum)
            .u8(self.mpi_last_reason_for_stopping_enum)
            .u8(self.gnss_uart_interrupt_enabled)
            .u8(self.gnss_rx_mode_enum)
            .bytes(&msg)
            .bytes(b"END\0");
        debug_assert_eq!(w.pos, BEACON_BASIC_PACKET_SIZE);
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sizes_match_c() {
        assert_eq!(TCMD_RESPONSE_MAX_DATA_BYTES_PER_PACKET, 186);
        assert_eq!(BULK_FILE_DOWNLINK_MAX_DATA_BYTES_PER_PACKET, 195);
        assert!(BEACON_BASIC_PACKET_SIZE <= AX100_DOWNLINK_MAX_BYTES);
        assert_eq!(BeaconBasic::default().pack().len(), BEACON_BASIC_PACKET_SIZE);
    }

    #[test]
    fn test_csp_header() {
        // (3<<30)|(1<<25)|(10<<20)|(10<<14)|(10<<8) = 0xC2A28A00
        assert_eq!(csp_header(), [0xC2, 0xA2, 0x8A, 0x00]);
        let p = DownlinkPacket::from_payload(&[0xAA; 300]);
        assert_eq!(p.as_bytes().len(), 204);
    }

    #[test]
    fn test_tcmd_response_split() {
        let resp = [b'x'; 400];
        let mut packets = std::vec::Vec::new();
        for_each_tcmd_response_payload::<()>(7, 0, 12, &resp, |p| {
            packets.push(p.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0].len(), AX100_DOWNLINK_MAX_BYTES);
        assert_eq!(packets[0][0], 0x04);
        assert_eq!(&packets[0][1..9], &7u64.to_le_bytes());
        assert_eq!((packets[2][12], packets[2][13]), (3, 3));
        assert_eq!(packets[2].len(), 14 + 400 - 2 * 186);
    }
}
