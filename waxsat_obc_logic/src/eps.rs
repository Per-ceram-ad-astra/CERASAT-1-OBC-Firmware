//! EPS (power system) data types, parsing, channel names, and calculations.
//!
//! Port of `eps_drivers/eps_types.h`, `eps_struct_packers.c`, `eps_types_to_json.c`,
//! `eps_channel_control.c` (names) and `eps_calculations.c`. Responses are little-endian and
//! packed; fields are read in declaration order, exactly like the C `memcpy` into packed structs.

use serde::Serialize;

pub const EPS_COMMAND_STID: u8 = 0x1A;
pub const EPS_COMMAND_IVID: u8 = 0x07;
pub const EPS_COMMAND_BID: u8 = 0x00;
/// Responses without parameters are 5 bytes.
pub const EPS_DEFAULT_RX_LEN_MIN: usize = 5;

pub const EPS_ACTIVE_CHANNEL_COUNT: usize = 17;
pub const EPS_MAX_ACTIVE_CHANNEL_NUMBER: u8 = 16;
pub const EPS_TOTAL_CHANNEL_COUNT: usize = 32;
pub const EPS_TOTAL_PCU_CHANNEL_COUNT: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EpsChannel {
    VbattStack = 0,
    Stack5v = 1,
    Ch2Unused5v = 2,
    Ch3Unused5v = 3,
    Mpi5v = 4,
    Stack3v3 = 5,
    Camera3v3 = 6,
    UhfAntennaDeploy3v3 = 7,
    Gnss3v3 = 8,
    Ch9UnusedVbatt = 9,
    Ch10UnusedVbatt = 10,
    Ch11UnusedVbatt = 11,
    Mpi12v = 12,
    Boom12v = 13,
    Ch14Unused3v3 = 14,
    Ch15Unused3v3 = 15,
    Ch16Unused28v6 = 16,
}

pub const CHANNELS: [EpsChannel; EPS_ACTIVE_CHANNEL_COUNT] = [
    EpsChannel::VbattStack,
    EpsChannel::Stack5v,
    EpsChannel::Ch2Unused5v,
    EpsChannel::Ch3Unused5v,
    EpsChannel::Mpi5v,
    EpsChannel::Stack3v3,
    EpsChannel::Camera3v3,
    EpsChannel::UhfAntennaDeploy3v3,
    EpsChannel::Gnss3v3,
    EpsChannel::Ch9UnusedVbatt,
    EpsChannel::Ch10UnusedVbatt,
    EpsChannel::Ch11UnusedVbatt,
    EpsChannel::Mpi12v,
    EpsChannel::Boom12v,
    EpsChannel::Ch14Unused3v3,
    EpsChannel::Ch15Unused3v3,
    EpsChannel::Ch16Unused28v6,
];

impl EpsChannel {
    #[must_use]
    pub fn from_number(n: u8) -> Option<Self> {
        CHANNELS.get(usize::from(n)).copied()
    }

    /// C: `EPS_channel_from_str()`: a number or an alias (case-insensitive).
    #[must_use]
    pub fn from_str(name: &str) -> Option<Self> {
        if let Ok(n) = name.parse::<u8>() {
            return Self::from_number(n);
        }
        const ALIASES: &[(&str, EpsChannel)] = &[
            ("vbatt_stack", EpsChannel::VbattStack),
            ("stack_vbatt", EpsChannel::VbattStack),
            ("stack_5v", EpsChannel::Stack5v),
            ("5v_stack", EpsChannel::Stack5v),
            ("stack_3v3", EpsChannel::Stack3v3),
            ("3v3_stack", EpsChannel::Stack3v3),
            ("camera", EpsChannel::Camera3v3),
            ("uhf_antenna_deploy", EpsChannel::UhfAntennaDeploy3v3),
            ("antenna_deploy", EpsChannel::UhfAntennaDeploy3v3),
            ("antenna", EpsChannel::UhfAntennaDeploy3v3),
            ("ants", EpsChannel::UhfAntennaDeploy3v3),
            ("gnss", EpsChannel::Gnss3v3),
            ("5v_mpi", EpsChannel::Mpi5v),
            ("mpi_5v", EpsChannel::Mpi5v),
            ("12v_mpi", EpsChannel::Mpi12v),
            ("mpi_12v", EpsChannel::Mpi12v),
            ("boom", EpsChannel::Boom12v),
        ];
        ALIASES.iter().find(|(a, _)| a.eq_ignore_ascii_case(name)).map(|&(_, c)| c)
    }

    /// C: `EPS_channel_to_str()`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::VbattStack => "VBATT_STACK",
            Self::Stack5v => "5V_STACK",
            Self::Ch2Unused5v => "5V_CH2_UNUSED",
            Self::Ch3Unused5v => "5V_CH3_UNUSED",
            Self::Mpi5v => "5V_MPI",
            Self::Stack3v3 => "3V3_STACK",
            Self::Camera3v3 => "3V3_CAMERA",
            Self::UhfAntennaDeploy3v3 => "3V3_UHF_ANTENNA_DEPLOY",
            Self::Gnss3v3 => "3V3_GNSS",
            Self::Ch9UnusedVbatt => "VBATT_CH9_UNUSED",
            Self::Ch10UnusedVbatt => "VBATT_CH10_UNUSED",
            Self::Ch11UnusedVbatt => "VBATT_CH11_UNUSED",
            Self::Mpi12v => "12V_MPI",
            Self::Boom12v => "12V_BOOM",
            Self::Ch14Unused3v3 => "3V3_CH14_UNUSED",
            Self::Ch15Unused3v3 => "3V3_CH15_UNUSED",
            Self::Ch16Unused28v6 => "28V6_CH16_UNUSED",
        }
    }
}

/// EPS modes (system status `mode`).
pub const EPS_MODE_STARTUP: u8 = 0;
pub const EPS_MODE_NOMINAL: u8 = 1;
pub const EPS_MODE_SAFETY: u8 = 2;
pub const EPS_MODE_EMERGENCY_LOW_POWER: u8 = 3;

/// Little-endian cursor over a response.
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    #[must_use]
    pub const fn new(buf: &'a [u8], pos: usize) -> Self {
        Self { buf, pos }
    }
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let mut out = [0u8; N];
        // Short responses read as zeros (cannot happen: lengths are checked by the driver).
        if let Some(s) = self.buf.get(self.pos..self.pos + N) {
            out.copy_from_slice(s);
        }
        self.pos += N;
        out
    }
    pub fn u8(&mut self) -> u8 {
        self.take::<1>()[0]
    }
    pub fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take())
    }
    pub fn i16(&mut self) -> i16 {
        i16::from_le_bytes(self.take())
    }
    pub fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take())
    }
    pub fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.take())
    }
    pub fn skip(&mut self, n: usize) {
        self.pos += n;
    }
    pub fn array<T, const N: usize>(&mut self, f: impl Fn(&mut Self) -> T) -> [T; N] {
        core::array::from_fn(|_| f(self))
    }
}

/// "VIPD" (voltage, current, power).
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Vpid {
    #[serde(rename = "mV")]
    pub voltage_mv: i16,
    #[serde(rename = "mA")]
    pub current_ma: i16,
    #[serde(rename = "cW")]
    pub power_cw: i16,
}

impl Vpid {
    pub fn read(r: &mut Reader<'_>) -> Self {
        Self { voltage_mv: r.i16(), current_ma: r.i16(), power_cw: r.i16() }
    }
}

/// "BPD" (battery pack).
#[derive(Clone, Copy, Debug, Default)]
pub struct BatteryPack {
    pub vip_bp_input: Vpid,
    pub bp_status_bitfield: u16,
    pub cell_voltage_each_cell_mv: [i16; 4],
    pub battery_temperature_each_sensor_cc: [i16; 3],
}

impl BatteryPack {
    pub fn read(r: &mut Reader<'_>) -> Self {
        Self {
            vip_bp_input: Vpid::read(r),
            bp_status_bitfield: r.u16(),
            cell_voltage_each_cell_mv: r.array(Reader::i16),
            battery_temperature_each_sensor_cc: r.array(Reader::i16),
        }
    }
}

/// C JSON hides the unsupported fields (cell voltages, temperature sensor 0).
impl Serialize for BatteryPack {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            vip_bp_input: &'a Vpid,
            bp_status_bitfield: u16,
            #[serde(rename = "battery_temperature_each_sensor_cC")]
            temps: [i16; 2],
        }
        View {
            vip_bp_input: &self.vip_bp_input,
            bp_status_bitfield: self.bp_status_bitfield,
            temps: [self.battery_temperature_each_sensor_cc[1], self.battery_temperature_each_sensor_cc[2]],
        }
        .serialize(s)
    }
}

/// "CCD" (conditioning channel / MPPT).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ConditioningChannel {
    pub vip_cc_output: Vpid,
    #[serde(rename = "volt_in_mppt_mV")]
    pub volt_in_mppt_mv: i16,
    #[serde(rename = "curr_in_mppt_mA")]
    pub curr_in_mppt_ma: i16,
    #[serde(rename = "volt_ou_mppt_mV")]
    pub volt_ou_mppt_mv: i16,
    #[serde(rename = "curr_ou_mppt_mA")]
    pub curr_ou_mppt_ma: i16,
}

impl ConditioningChannel {
    pub fn read(r: &mut Reader<'_>) -> Self {
        Self {
            vip_cc_output: Vpid::read(r),
            volt_in_mppt_mv: r.i16(),
            curr_in_mppt_ma: r.i16(),
            volt_ou_mppt_mv: r.i16(),
            curr_ou_mppt_ma: r.i16(),
        }
    }
}

/// "CCSD" (conditioning channel, short).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ConditioningChannelShort {
    #[serde(rename = "volt_in_mppt_mV")]
    pub volt_in_mppt_mv: i16,
    #[serde(rename = "curr_in_mppt_mA")]
    pub curr_in_mppt_ma: i16,
    #[serde(rename = "volt_ou_mppt_mV")]
    pub volt_ou_mppt_mv: i16,
    #[serde(rename = "curr_ou_mppt_mA")]
    pub curr_ou_mppt_ma: i16,
}

impl ConditioningChannelShort {
    pub fn read(r: &mut Reader<'_>) -> Self {
        Self { volt_in_mppt_mv: r.i16(), curr_in_mppt_ma: r.i16(), volt_ou_mppt_mv: r.i16(), curr_ou_mppt_ma: r.i16() }
    }
}

/// 0x40: Get System Status (data at offset 5).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct SystemStatus {
    pub mode: u8,
    pub config_changed_since_boot: u8,
    pub reset_cause: u8,
    pub uptime_sec: u32,
    pub error_code: u16,
    pub rst_cnt_pwron: u16,
    pub rst_cnt_wdg: u16,
    pub rst_cnt_cmd: u16,
    pub rst_cnt_mcu: u16,
    pub rst_cnt_emlopo: u16,
    pub time_since_prev_cmd_sec: u16,
    pub unix_time_sec: u32,
    pub calendar_years_since_2000: u8,
    pub calendar_month: u8,
    pub calendar_day: u8,
    pub calendar_hour: u8,
    pub calendar_minute: u8,
    pub calendar_second: u8,
}

pub const SYSTEM_STATUS_RX_LEN: usize = 36;

impl SystemStatus {
    #[must_use]
    pub fn parse(rx: &[u8]) -> Self {
        let mut r = Reader::new(rx, 5);
        Self {
            mode: r.u8(),
            config_changed_since_boot: r.u8(),
            reset_cause: r.u8(),
            uptime_sec: r.u32(),
            error_code: r.u16(),
            rst_cnt_pwron: r.u16(),
            rst_cnt_wdg: r.u16(),
            rst_cnt_cmd: r.u16(),
            rst_cnt_mcu: r.u16(),
            rst_cnt_emlopo: r.u16(),
            time_since_prev_cmd_sec: r.u16(),
            unix_time_sec: r.u32(),
            calendar_years_since_2000: r.u8(),
            calendar_month: r.u8(),
            calendar_day: r.u8(),
            calendar_hour: r.u8(),
            calendar_minute: r.u8(),
            calendar_second: r.u8(),
        }
    }
}

/// 0x42: Get PDU Overcurrent Fault State (data at offset 6).
#[derive(Clone, Copy, Debug)]
pub struct PduOvercurrentFaultState {
    pub stat_ch_on_bitfield: u16,
    pub stat_ch_ext_on_bitfield: u16,
    pub stat_ch_overcurrent_fault_bitfield: u16,
    pub stat_ch_ext_overcurrent_fault_bitfield: u16,
    pub overcurrent_fault_count_each_channel: [u16; EPS_TOTAL_CHANNEL_COUNT],
}

pub const PDU_OVERCURRENT_FAULT_STATE_RX_LEN: usize = 78;

impl PduOvercurrentFaultState {
    #[must_use]
    pub fn parse(rx: &[u8]) -> Self {
        let mut r = Reader::new(rx, 6);
        Self {
            stat_ch_on_bitfield: r.u16(),
            stat_ch_ext_on_bitfield: r.u16(),
            stat_ch_overcurrent_fault_bitfield: r.u16(),
            stat_ch_ext_overcurrent_fault_bitfield: r.u16(),
            overcurrent_fault_count_each_channel: r.array(Reader::u16),
        }
    }

    /// C: `EPS_calculate_total_fault_count()`.
    #[must_use]
    pub fn total_fault_count(&self) -> u32 {
        self.overcurrent_fault_count_each_channel.iter().map(|&c| u32::from(c)).sum()
    }
}

/// C JSON: channels 0-16, then the sum of channels 17+ as an 18th entry.
impl Serialize for PduOvercurrentFaultState {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View {
            stat_ch_on_bitfield: u16,
            stat_ch_ext_on_bitfield: u16,
            stat_ch_overcurrent_fault_bitfield: u16,
            stat_ch_ext_overcurrent_fault_bitfield: u16,
            overcurrent_fault_count_each_channel: [u32; 18],
        }
        let c = &self.overcurrent_fault_count_each_channel;
        let mut counts = [0u32; 18];
        for (i, v) in counts.iter_mut().enumerate().take(17) {
            *v = u32::from(c[i]);
        }
        counts[17] = c[17..].iter().map(|&x| u32::from(x)).sum();
        View {
            stat_ch_on_bitfield: self.stat_ch_on_bitfield,
            stat_ch_ext_on_bitfield: self.stat_ch_ext_on_bitfield,
            stat_ch_overcurrent_fault_bitfield: self.stat_ch_overcurrent_fault_bitfield,
            stat_ch_ext_overcurrent_fault_bitfield: self.stat_ch_ext_overcurrent_fault_bitfield,
            overcurrent_fault_count_each_channel: counts,
        }
        .serialize(s)
    }
}

pub const EPS_ABF_PIN_NOT_APPLIED: u8 = 0x00;
pub const EPS_ABF_PIN_APPLIED: u8 = 0xAB;
pub const PBU_ABF_PLACED_STATE_RX_LEN: usize = 8;

/// 0x44: Get PBU ABF Placed State.
#[derive(Clone, Copy, Debug)]
pub struct PbuAbfPlacedState {
    pub abf_placed_0: u8,
    pub abf_placed_1: u8,
}

impl PbuAbfPlacedState {
    /// # Errors
    /// 20/21 if a byte is not a valid state (C error codes).
    pub fn parse(rx: &[u8]) -> Result<Self, u8> {
        let valid = |b: u8| b == EPS_ABF_PIN_APPLIED || b == EPS_ABF_PIN_NOT_APPLIED;
        if !valid(rx[6]) {
            return Err(20);
        }
        if !valid(rx[7]) {
            return Err(21);
        }
        Ok(Self { abf_placed_0: rx[6], abf_placed_1: rx[7] })
    }
}

impl Serialize for PbuAbfPlacedState {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View {
            abf_placed_0: u8,
            abf_placed_1: u8,
            abf_placed_0_str: &'static str,
            abf_placed_1_str: &'static str,
        }
        let name = |b: u8| if b == EPS_ABF_PIN_APPLIED { "APPLIED" } else { "NOT_APPLIED" };
        View {
            abf_placed_0: self.abf_placed_0,
            abf_placed_1: self.abf_placed_1,
            abf_placed_0_str: name(self.abf_placed_0),
            abf_placed_1_str: name(self.abf_placed_1),
        }
        .serialize(s)
    }
}

/// 0x52/0x54: PDU housekeeping (data at offset 6).
#[derive(Clone, Copy, Debug)]
pub struct PduHousekeeping {
    pub voltage_internal_board_supply_mv: i16,
    pub temperature_mcu_cc: i16,
    pub vip_total_input: Vpid,
    pub stat_ch_on_bitfield: u16,
    pub stat_ch_ext_on_bitfield: u16,
    pub stat_ch_overcurrent_fault_bitfield: u16,
    pub stat_ch_ext_overcurrent_fault_bitfield: u16,
    pub vip_each_voltage_domain: [Vpid; 7],
    pub vip_each_channel: [Vpid; EPS_TOTAL_CHANNEL_COUNT],
}

pub const PDU_HOUSEKEEPING_RX_LEN: usize = 258;

impl PduHousekeeping {
    #[must_use]
    pub fn parse(rx: &[u8]) -> Self {
        let mut r = Reader::new(rx, 6);
        Self {
            voltage_internal_board_supply_mv: r.i16(),
            temperature_mcu_cc: r.i16(),
            vip_total_input: Vpid::read(&mut r),
            stat_ch_on_bitfield: r.u16(),
            stat_ch_ext_on_bitfield: r.u16(),
            stat_ch_overcurrent_fault_bitfield: r.u16(),
            stat_ch_ext_overcurrent_fault_bitfield: r.u16(),
            vip_each_voltage_domain: r.array(Vpid::read),
            vip_each_channel: r.array(Vpid::read),
        }
    }

    /// Channels 0..=31 that are on.
    #[must_use]
    pub fn channels_on_bitfield(&self) -> u32 {
        (u32::from(self.stat_ch_ext_on_bitfield) << 16) | u32::from(self.stat_ch_on_bitfield)
    }
}

impl Serialize for PduHousekeeping {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            #[serde(rename = "voltage_internal_board_supply_mV")]
            v: i16,
            #[serde(rename = "temperature_mcu_cC")]
            t: i16,
            vip_total_input: &'a Vpid,
            stat_ch_on_bitfield: u16,
            stat_ch_ext_on_bitfield: u16,
            stat_ch_overcurrent_fault_bitfield: u16,
            stat_ch_ext_overcurrent_fault_bitfield: u16,
            vip_each_voltage_domain: &'a [Vpid; 7],
            vip_each_channel: &'a [Vpid],
        }
        View {
            v: self.voltage_internal_board_supply_mv,
            t: self.temperature_mcu_cc,
            vip_total_input: &self.vip_total_input,
            stat_ch_on_bitfield: self.stat_ch_on_bitfield,
            stat_ch_ext_on_bitfield: self.stat_ch_ext_on_bitfield,
            stat_ch_overcurrent_fault_bitfield: self.stat_ch_overcurrent_fault_bitfield,
            stat_ch_ext_overcurrent_fault_bitfield: self.stat_ch_ext_overcurrent_fault_bitfield,
            vip_each_voltage_domain: &self.vip_each_voltage_domain,
            vip_each_channel: &self.vip_each_channel[..EPS_ACTIVE_CHANNEL_COUNT],
        }
        .serialize(s)
    }
}

/// C: `EPS_struct_pdu_housekeeping_data_eng_TO_short_json()`: only channels that are on, by name.
pub struct PduActiveChannels<'a>(pub &'a PduHousekeeping);

impl Serialize for PduActiveChannels<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        struct Channels<'a>(&'a PduHousekeeping);
        impl Serialize for Channels<'_> {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                let mut m = s.serialize_map(None)?;
                for ch in CHANNELS {
                    if self.0.channels_on_bitfield() & (1u32 << (ch as u8)) != 0 {
                        m.serialize_entry(ch.name(), &self.0.vip_each_channel[ch as usize])?;
                    }
                }
                m.end()
            }
        }
        let mut m = s.serialize_map(Some(2))?;
        m.serialize_entry("vip_total_input", &self.0.vip_total_input)?;
        m.serialize_entry("channels", &Channels(self.0))?;
        m.end()
    }
}

/// C: `EPS_struct_single_channel_data_eng_TO_json()`.
#[derive(Serialize)]
pub struct SingleChannelData {
    pub ch_num: u8,
    pub ch_name: &'static str,
    #[serde(rename = "mV")]
    pub voltage_mv: i16,
    #[serde(rename = "mA")]
    pub current_ma: i16,
    #[serde(rename = "cW")]
    pub power_cw: i16,
}

impl SingleChannelData {
    #[must_use]
    pub fn new(data: &PduHousekeeping, ch: EpsChannel) -> Self {
        let v = data.vip_each_channel[ch as usize];
        Self { ch_num: ch as u8, ch_name: ch.name(), voltage_mv: v.voltage_mv, current_ma: v.current_ma, power_cw: v.power_cw }
    }
}

/// 0x62/0x64: PBU housekeeping (data at offset 6).
#[derive(Clone, Copy, Debug, Default)]
pub struct PbuHousekeeping {
    pub voltage_internal_board_supply_mv: i16,
    pub temperature_mcu_cc: i16,
    pub vip_total_input: Vpid,
    pub battery_pack_status_bitfield: u16,
    pub battery_pack_info_each_pack: [BatteryPack; 3],
}

pub const PBU_HOUSEKEEPING_RX_LEN: usize = 84;

impl PbuHousekeeping {
    #[must_use]
    pub fn parse(rx: &[u8]) -> Self {
        let mut r = Reader::new(rx, 6);
        Self {
            voltage_internal_board_supply_mv: r.i16(),
            temperature_mcu_cc: r.i16(),
            vip_total_input: Vpid::read(&mut r),
            battery_pack_status_bitfield: r.u16(),
            battery_pack_info_each_pack: r.array(BatteryPack::read),
        }
    }
}

/// Only the first battery pack is present (as in the C JSON).
impl Serialize for PbuHousekeeping {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            #[serde(rename = "voltage_internal_board_supply_mV")]
            v: i16,
            #[serde(rename = "temperature_mcu_cC")]
            t: i16,
            vip_total_input: &'a Vpid,
            battery_pack_status_bitfield: u16,
            battery_pack: &'a BatteryPack,
        }
        View {
            v: self.voltage_internal_board_supply_mv,
            t: self.temperature_mcu_cc,
            vip_total_input: &self.vip_total_input,
            battery_pack_status_bitfield: self.battery_pack_status_bitfield,
            battery_pack: &self.battery_pack_info_each_pack[0],
        }
        .serialize(s)
    }
}

/// 0x72/0x74: PCU housekeeping (data at offset 6).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct PcuHousekeeping {
    #[serde(rename = "voltage_internal_board_supply_mV")]
    pub voltage_internal_board_supply_mv: i16,
    #[serde(rename = "temperature_mcu_cC")]
    pub temperature_mcu_cc: i16,
    pub vip_total_input: Vpid,
    pub conditioning_channel_info_each_channel: [ConditioningChannel; EPS_TOTAL_PCU_CHANNEL_COUNT],
}

pub const PCU_HOUSEKEEPING_RX_LEN: usize = 72;

impl PcuHousekeeping {
    #[must_use]
    pub fn parse(rx: &[u8]) -> Self {
        let mut r = Reader::new(rx, 6);
        Self {
            voltage_internal_board_supply_mv: r.i16(),
            temperature_mcu_cc: r.i16(),
            vip_total_input: Vpid::read(&mut r),
            conditioning_channel_info_each_channel: r.array(ConditioningChannel::read),
        }
    }

    fn total_cw(&self, f: impl Fn(&ConditioningChannel) -> (i16, i16)) -> i32 {
        #[allow(clippy::cast_possible_truncation)]
        self.conditioning_channel_info_each_channel
            .iter()
            .map(|c| {
                let (mv, ma) = f(c);
                (f32::from(mv) * f32::from(ma) * 1e-4) as i32
            })
            .sum()
    }

    /// C: `EPS_calculate_total_pcu_power_input_cW()`.
    #[must_use]
    pub fn total_power_input_cw(&self) -> i32 {
        self.total_cw(|c| (c.volt_in_mppt_mv, c.curr_in_mppt_ma))
    }

    /// C: `EPS_calculate_total_pcu_power_output_cW()`.
    #[must_use]
    pub fn total_power_output_cw(&self) -> i32 {
        self.total_cw(|c| (c.volt_ou_mppt_mv, c.curr_ou_mppt_ma))
    }
}

/// 0xA2/0xA4: PIU housekeeping (data at offset 6).
///
/// Note: like the C struct (see its FIXME), the fields after `vd2_voltage_mv` may not be in the
/// order the EPS sends them.
#[derive(Clone, Copy, Debug)]
pub struct PiuHousekeeping {
    pub voltage_internal_board_supply_mv: i16,
    pub temperature_mcu_cc: i16,
    pub vip_dist_input: Vpid,
    pub vip_batt_input: Vpid,
    pub stat_ch_on_bitfield: u16,
    pub stat_ch_overcurrent_fault_bitfield: u16,
    pub battery_status_bitfield: u16,
    pub battery_temp2_cc: i16,
    pub battery_temp3_cc: i16,
    pub vd0_voltage_mv: u16,
    pub vd1_voltage_mv: u16,
    pub vd2_voltage_mv: u16,
    pub vip_each_channel: [Vpid; EPS_TOTAL_CHANNEL_COUNT],
    pub conditioning_channel_info_each_channel: [ConditioningChannelShort; 5],
    pub stat_ch_ext_on_bitfield: u16,
    pub stat_ch_ext_overcurrent_fault_bitfield: u16,
}

pub const PIU_HOUSEKEEPING_RX_LEN: usize = 274;

impl PiuHousekeeping {
    #[must_use]
    pub fn parse(rx: &[u8]) -> Self {
        let mut r = Reader::new(rx, 6);
        Self {
            voltage_internal_board_supply_mv: r.i16(),
            temperature_mcu_cc: r.i16(),
            vip_dist_input: Vpid::read(&mut r),
            vip_batt_input: Vpid::read(&mut r),
            stat_ch_on_bitfield: r.u16(),
            stat_ch_overcurrent_fault_bitfield: r.u16(),
            battery_status_bitfield: r.u16(),
            battery_temp2_cc: r.i16(),
            battery_temp3_cc: r.i16(),
            vd0_voltage_mv: r.u16(),
            vd1_voltage_mv: r.u16(),
            vd2_voltage_mv: r.u16(),
            vip_each_channel: r.array(Vpid::read),
            conditioning_channel_info_each_channel: r.array(ConditioningChannelShort::read),
            stat_ch_ext_on_bitfield: r.u16(),
            stat_ch_ext_overcurrent_fault_bitfield: r.u16(),
        }
    }
}

impl Serialize for PiuHousekeeping {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            #[serde(rename = "voltage_internal_board_supply_mV")]
            v: i16,
            #[serde(rename = "temperature_mcu_cC")]
            t: i16,
            vip_dist_input: &'a Vpid,
            vip_batt_input: &'a Vpid,
            stat_ch_on_bitfield: u16,
            stat_ch_overcurrent_fault_bitfield: u16,
            battery_status_bitfield: u16,
            #[serde(rename = "battery_temp2_cC")]
            battery_temp2_cc: i16,
            #[serde(rename = "battery_temp3_cC")]
            battery_temp3_cc: i16,
            #[serde(rename = "vd012_voltage_mV")]
            vd012: [u16; 3],
            vip_each_channel: &'a [Vpid],
            conditioning_channel_info_each_channel: &'a [ConditioningChannelShort; 5],
            stat_ch_ext_on_bitfield: u16,
            stat_ch_ext_overcurrent_fault_bitfield: u16,
        }
        View {
            v: self.voltage_internal_board_supply_mv,
            t: self.temperature_mcu_cc,
            vip_dist_input: &self.vip_dist_input,
            vip_batt_input: &self.vip_batt_input,
            stat_ch_on_bitfield: self.stat_ch_on_bitfield,
            stat_ch_overcurrent_fault_bitfield: self.stat_ch_overcurrent_fault_bitfield,
            battery_status_bitfield: self.battery_status_bitfield,
            battery_temp2_cc: self.battery_temp2_cc,
            battery_temp3_cc: self.battery_temp3_cc,
            vd012: [self.vd0_voltage_mv, self.vd1_voltage_mv, self.vd2_voltage_mv],
            vip_each_channel: &self.vip_each_channel[..EPS_ACTIVE_CHANNEL_COUNT],
            conditioning_channel_info_each_channel: &self.conditioning_channel_info_each_channel,
            stat_ch_ext_on_bitfield: self.stat_ch_ext_on_bitfield,
            stat_ch_ext_overcurrent_fault_bitfield: self.stat_ch_ext_overcurrent_fault_bitfield,
        }
        .serialize(s)
    }
}

/// C: `EPS_convert_battery_voltage_to_percent()` (linear between 12.4 V and 16.0 V).
#[must_use]
pub fn battery_voltage_to_percent(battery: &BatteryPack) -> f32 {
    const MIN_MV: f32 = 12400.0;
    const MAX_MV: f32 = 16000.0;
    (f32::from(battery.vip_bp_input.voltage_mv) - MIN_MV) / (MAX_MV - MIN_MV) * 100.0
}

/// C: `EPS_get_enabled_channels_json()`: names of channels 0..=16 that are on.
#[must_use]
pub fn enabled_channel_names(bitfield_1: u16, bitfield_2: u16) -> heapless::Vec<&'static str, EPS_ACTIVE_CHANNEL_COUNT> {
    let bits = (u32::from(bitfield_2) << 16) | u32::from(bitfield_1);
    CHANNELS.iter().filter(|&&c| bits & (1 << (c as u8)) != 0).map(|c| c.name()).collect()
}

/// Build a command: STID, IVID, CC, BID, then args.
#[must_use]
pub fn build_command(cc: u8, args: &[u8]) -> heapless::Vec<u8, 16> {
    let mut v = heapless::Vec::new();
    let _ = v.extend_from_slice(&[EPS_COMMAND_STID, EPS_COMMAND_IVID, cc, EPS_COMMAND_BID]);
    let _ = v.extend_from_slice(args);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_names() {
        assert_eq!(EpsChannel::from_str("GNSS"), Some(EpsChannel::Gnss3v3));
        assert_eq!(EpsChannel::from_str("13"), Some(EpsChannel::Boom12v));
        assert_eq!(EpsChannel::from_str("17"), None);
        assert_eq!(EpsChannel::from_str("bogus"), None);
        assert_eq!(EpsChannel::Mpi12v.name(), "12V_MPI");
    }

    #[test]
    fn system_status_layout() {
        let mut rx = [0u8; SYSTEM_STATUS_RX_LEN];
        rx[5] = 1; // mode
        rx[8..12].copy_from_slice(&1234u32.to_le_bytes()); // uptime
        rx[26..30].copy_from_slice(&1_700_000_000u32.to_le_bytes()); // unix time
        rx[35] = 59; // calendar second (last byte)
        let s = SystemStatus::parse(&rx);
        assert_eq!(s.mode, 1);
        assert_eq!(s.uptime_sec, 1234);
        assert_eq!(s.unix_time_sec, 1_700_000_000);
        assert_eq!(s.calendar_second, 59);
    }

    #[test]
    fn struct_sizes_match_rx_lengths() {
        // Data starts at 6 (5 for system status); sizes from the packed C structs.
        assert_eq!(6 + 8 + 32 * 2, PDU_OVERCURRENT_FAULT_STATE_RX_LEN);
        assert_eq!(6 + 4 + 6 + 8 + 7 * 6 + 32 * 6, PDU_HOUSEKEEPING_RX_LEN);
        assert_eq!(6 + 4 + 6 + 2 + 3 * (6 + 2 + 8 + 6), PBU_HOUSEKEEPING_RX_LEN);
        assert_eq!(6 + 4 + 6 + 4 * 14, PCU_HOUSEKEEPING_RX_LEN);
        assert_eq!(6 + 4 + 12 + 10 + 6 + 32 * 6 + 5 * 8 + 4, PIU_HOUSEKEEPING_RX_LEN);
    }

    #[test]
    fn fault_json() {
        let mut rx = [0u8; PDU_OVERCURRENT_FAULT_STATE_RX_LEN];
        rx[14] = 2; // ch0 count
        rx[14 + 2 * 20] = 3; // ch20 count
        let f = PduOvercurrentFaultState::parse(&rx);
        assert_eq!(f.total_fault_count(), 5);
        let mut buf = [0u8; 512];
        let n = serde_json_core::to_slice(&f, &mut buf).unwrap();
        let s = core::str::from_utf8(&buf[..n]).unwrap();
        assert!(s.ends_with("[2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,3]}"), "{s}");
    }

    #[test]
    fn active_channels_json() {
        let mut rx = [0u8; PDU_HOUSEKEEPING_RX_LEN];
        rx[6 + 4 + 6..6 + 4 + 6 + 2].copy_from_slice(&0b1_0000_0001u16.to_le_bytes()); // ch0, ch8 on
        let d = PduHousekeeping::parse(&rx);
        let mut buf = [0u8; 512];
        let n = serde_json_core::to_slice(&PduActiveChannels(&d), &mut buf).unwrap();
        let s = core::str::from_utf8(&buf[..n]).unwrap();
        assert_eq!(
            s,
            r#"{"vip_total_input":{"mV":0,"mA":0,"cW":0},"channels":{"VBATT_STACK":{"mV":0,"mA":0,"cW":0},"3V3_GNSS":{"mV":0,"mA":0,"cW":0}}}"#
        );
        assert_eq!(enabled_channel_names(0b1_0000_0001, 0).as_slice(), &["VBATT_STACK", "3V3_GNSS"]);
    }
}
