use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommsSetRfSwitchControlModeArgs<'a> {
    /// e.g. "TOGGLE_BEFORE_EVERY_BEACON", "FORCE_ANT1", "FORCE_ANT2", "USE_ADCS_NORMAL", "USE_ADCS_FLIPPED".
    pub mode: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommsBulkDownlinkStartArgs<'a> {
    pub file_path: &'a str,
    pub start_offset: u32,
    /// 0 = up to the 1 MB maximum.
    pub max_bytes: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommsBulkUplinkOpenArgs<'a> {
    pub file_path: &'a str,
    /// "truncate" or "append".
    pub mode: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommsBulkUplinkHexArgs<'a> {
    /// Up to 200 bytes.
    pub data_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommsBulkUplinkBase64Args<'a> {
    /// Up to 200 bytes.
    pub data_base64: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommsBulkUplinkSeekArgs {
    pub position: u32,
}
