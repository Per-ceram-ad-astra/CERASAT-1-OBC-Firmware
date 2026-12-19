use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntBusArgs<'a> {
    /// "A" (I2C2, MCU A) or "B" (I2C3, MCU B).
    pub bus: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntAntennaArgs<'a> {
    pub bus: &'a str,
    /// 1 to 4.
    pub antenna: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntDeployArgs<'a> {
    pub bus: &'a str,
    /// 1 to 4.
    pub antenna: u8,
    pub activation_time_sec: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntAutoDeployArgs<'a> {
    pub bus: &'a str,
    pub activation_time_sec: u8,
}
