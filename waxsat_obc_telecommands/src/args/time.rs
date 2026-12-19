use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSystemTimeArgs {
    /// Unix epoch time in milliseconds.
    pub unix_epoch_time_ms: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectSystemTimeArgs {
    /// Positive = forward in time, negative = backward.
    pub correction_time_ms: i64,
}
