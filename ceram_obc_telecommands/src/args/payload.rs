//! Camera and boom telecommand arguments.

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraChangeBaudRateArgs {
    /// 1200, 2400, 9600, 19200, 38400, 57600, 115200, 230400, 460800 or 921600.
    pub baud_rate: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraCaptureArgs<'a> {
    pub file_path: &'a str,
    /// "d" (day), "m" (medium), "n" (night) or "s" (star).
    pub lighting_mode: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoomDeployTimedArgs {
    /// 1 or 2, or 0 for both.
    pub channel: u8,
    /// At most 14100.
    pub duration_ms: u32,
}
