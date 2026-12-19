use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpsSwitchToModeArgs<'a> {
    /// "nominal" or "safety".
    pub mode: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpsSetChannelEnabledArgs<'a> {
    /// Channel number (0-16) or name (e.g., "gnss", "mpi_12v", "boom").
    pub channel: &'a str,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpsChannelArgs<'a> {
    /// Channel number (0-16) or name.
    pub channel: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpsSetCurrentThresholdArgs<'a> {
    /// Channel number (0-16) or name.
    pub channel: &'a str,
    /// Overcurrent threshold in mA. 0 disables the check for the channel.
    pub threshold_ma: u16,
}
