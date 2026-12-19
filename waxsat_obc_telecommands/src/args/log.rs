use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogSinkStateArgs<'a> {
    /// Sink name: "UHF_RADIO", "FILE", or "UMBILICAL".
    pub sink: &'a str,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogSystemStateArgs<'a> {
    /// System name (e.g., "OBC", "EPS", "GNSS").
    pub system: &'a str,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogSystemSeverityMaskArgs<'a> {
    pub system: &'a str,
    /// Bitmask: DEBUG=1, NORMAL=2, WARNING=4, ERROR=8, CRITICAL=16.
    pub severity_mask: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogReportMessagesArgs {
    /// Skip this many of the most recent messages.
    pub offset: u32,
    /// Number of messages (0 = all).
    pub count: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogReportNLatestArgs {
    pub count: u32,
}
