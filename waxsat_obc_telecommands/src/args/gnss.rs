use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GnssSendCmdArgs<'a> {
    /// ASCII command, e.g. "log bestxyza once" (a newline is appended).
    pub cmd: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GnssFirehoseArgs<'a> {
    pub file_path: &'a str,
}
