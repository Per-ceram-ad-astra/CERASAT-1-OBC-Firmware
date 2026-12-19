//! ISIS antenna deployment system: response decoding. Port of `ant_commands.c`.

use serde::Serialize;

/// C: `ANT_POWER_ON_BOOTUP_DURATION_MS`.
pub const POWER_ON_BOOTUP_DURATION_MS: u64 = 800;

/// C: `ANT_deployment_status_struct_t`. Fields are 0/1 like the C JSON.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DeploymentStatus {
    pub antenna_1_deployed: u8,
    pub antenna_1_deployment_time_limit_reached: u8,
    pub antenna_1_deployment_system_active: u8,
    pub antenna_2_deployed: u8,
    pub antenna_2_deployment_time_limit_reached: u8,
    pub antenna_2_deployment_system_active: u8,
    pub antenna_3_deployed: u8,
    pub antenna_3_deployment_time_limit_reached: u8,
    pub antenna_3_deployment_system_active: u8,
    pub antenna_4_deployed: u8,
    pub antenna_4_deployment_time_limit_reached: u8,
    pub antenna_4_deployment_system_active: u8,
    pub independent_burn: u8,
    pub ignoring_deployment_switches: u8,
    pub antenna_system_armed: u8,
}

impl DeploymentStatus {
    /// Decode the 2-byte status report. A deployed antenna reads as a 0 bit.
    #[must_use]
    pub const fn from_bytes(raw: [u8; 2]) -> Self {
        const fn bit(b: u8, pos: u8) -> u8 {
            (b >> pos) & 1
        }
        Self {
            antenna_1_deployed: 1 - bit(raw[1], 7),
            antenna_1_deployment_time_limit_reached: bit(raw[1], 6),
            antenna_1_deployment_system_active: bit(raw[1], 5),
            antenna_2_deployed: 1 - bit(raw[1], 3),
            antenna_2_deployment_time_limit_reached: bit(raw[1], 2),
            antenna_2_deployment_system_active: bit(raw[1], 1),
            antenna_3_deployed: 1 - bit(raw[0], 7),
            antenna_3_deployment_time_limit_reached: bit(raw[0], 6),
            antenna_3_deployment_system_active: bit(raw[0], 5),
            antenna_4_deployed: 1 - bit(raw[0], 3),
            antenna_4_deployment_time_limit_reached: bit(raw[0], 2),
            antenna_4_deployment_system_active: bit(raw[0], 1),
            independent_burn: bit(raw[0], 4),
            ignoring_deployment_switches: bit(raw[1], 0),
            antenna_system_armed: bit(raw[0], 0),
        }
    }

    #[must_use]
    pub const fn all_deployed(&self) -> bool {
        self.antenna_1_deployed == 1 && self.antenna_2_deployed == 1 && self.antenna_3_deployed == 1 && self.antenna_4_deployed == 1
    }
}

/// C: `ANT_convert_raw_temp_to_cCelsius()`.
#[must_use]
pub fn raw_temp_to_cc(raw: u16) -> i16 {
    ((f32::from(raw) * -0.29648 + 193.375) * 100.0) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_bits() {
        // All switch bits set = nothing deployed; armed.
        let s = DeploymentStatus::from_bytes([0x89, 0x88]);
        assert!(!s.all_deployed());
        assert_eq!(s.antenna_system_armed, 1);
        let s = DeploymentStatus::from_bytes([0x00, 0x00]);
        assert!(s.all_deployed());
        assert_eq!(raw_temp_to_cc(0), 19337);
    }
}
