use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct I2cBusArgs {
    /// 1 to 4.
    pub bus: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UartSendHexArgs<'a> {
    /// MPI, AX100, GNSS, CAMERA, EPS, or TELECOMMAND/DEBUG.
    pub port: &'a str,
    pub data_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UartSendStrArgs<'a> {
    pub port: &'a str,
    pub data: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UartSetBaudRateArgs<'a> {
    pub port: &'a str,
    pub baud_rate: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObcReadTemperatureComplexArgs {
    /// 9 to 12 bits.
    pub precision_bits: u8,
}
