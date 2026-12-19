use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MpiSendCommandArgs<'a> {
    /// Command bytes as hex (at least 3 bytes, e.g. "54 43 01").
    pub command_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MpiSetTransceiverModeArgs<'a> {
    /// MISO, MOSI, DUPLEX, or anything else for inactive.
    pub mode: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MpiEnableActiveModeArgs<'a> {
    pub file_path: &'a str,
}
