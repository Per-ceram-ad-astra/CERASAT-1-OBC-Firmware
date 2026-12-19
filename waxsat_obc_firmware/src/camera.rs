//! piCAM camera on UART4. Port of `camera/camera_init.c` and `camera/camera_capture.c`.

use waxsat_obc_logic::eps::EpsChannel;
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use embassy_time::{Duration, Instant, Timer};

use crate::uart::{self, Port};
use crate::{eps, fs};

const NO_LOG_FILE: LogSink = LogSink::all_except(LogSink::FILE);
const RX_TOTAL_TIMEOUT: Duration = Duration::from_millis(20_000);

/// C: `CAM_change_baudrate()`: tell the camera, then follow it.
pub async fn change_baudrate(baud: u32) -> Result<(), u8> {
    const RATES: [u32; 10] = [
        1200, 2400, 9600, 19200, 38400, 57600, 115_200, 230_400, 460_800, 921_600,
    ];
    let code = RATES.iter().position(|&r| r == baud).ok_or(10u8)? as u8;
    uart::write(Port::Camera, &[b'0' + code]).map_err(|_| 11u8)?;
    Timer::after_millis(50).await;
    uart::set_baud_rate(Port::Camera, baud)
        .await
        .map_err(|_| 12u8)
}

async fn power_off() {
    if let Err(e) = eps::set_channel_enabled(EpsChannel::Camera3v3, false).await {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Warning,
            LogSink::ALL,
            "Error disabling camera EPS channel: status={}. Continuing.",
            e
        );
    }
}

/// C: `CAM_setup()`.
pub async fn setup() -> Result<(), u8> {
    if let Err(e) = change_baudrate(115_200).await {
        log_message!(
            LogSystem::Boom,
            LogSeverity::Error,
            LogSink::ALL,
            "Error changing camera baudrate to 115200. Error code {}",
            e
        );
        return Err(e);
    }
    if let Err(e) = eps::set_channel_enabled(EpsChannel::Camera3v3, true).await {
        log_message!(
            LogSystem::Eps,
            LogSeverity::Warning,
            LogSink::ALL,
            "Error enabling camera power channel in CAM_setup: status={}. Continuing.",
            e
        );
    }
    Timer::after_millis(500).await;
    if let Err(e) = change_baudrate(230_400).await {
        log_message!(
            LogSystem::Boom,
            LogSeverity::Error,
            LogSink::ALL,
            "Error changing camera baudrate: CAM_change_baudrate returned {}",
            e
        );
        power_off().await;
        return Err(2);
    }
    Ok(())
}

/// C: `CAM_test()`: request and validate the camera's test string.
pub async fn test() -> Result<(), u8> {
    const BORDER: &[u8] = b"@----------------------------------------------------------------";
    let mut buf = [0u8; 200];
    let n = {
        let mut guard = uart::lock_rx(Port::Camera).await;
        let Some(rx) = guard.as_mut() else {
            return Err(3);
        };
        uart::drain(Port::Camera, rx).await;
        if uart::write(Port::Camera, b"t").is_err() {
            drop(guard);
            power_off().await;
            return Err(1);
        }
        uart::read_until_idle(
            Port::Camera,
            rx,
            &mut buf,
            Duration::from_millis(2000),
            Duration::from_millis(500),
        )
        .await
        .unwrap_or(0)
    };
    let resp = &buf[..n];
    log_message!(
        LogSystem::Boom,
        LogSeverity::Debug,
        LogSink::ALL,
        "Camera test response:\n{}\nEND RESPONSE\n",
        core::str::from_utf8(resp).unwrap_or("<non-UTF-8>")
    );
    let contains = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    let code = if n == 0 {
        5
    } else if !contains(resp, b"piCAM/FM Test String Transmission") {
        6
    } else if !resp.starts_with(BORDER) {
        7
    } else if !contains(&resp[BORDER.len()..], BORDER) {
        8
    } else {
        return Ok(());
    };
    power_off().await;
    Err(code)
}

/// C: `CAM_capture_status_enum` values.
pub mod capture_status {
    pub const WRONG_INPUT: u8 = 1;
    pub const LFS_NOT_MOUNTED: u8 = 2;
    pub const LFS_FAILED_OPENING_CREATING_FILE: u8 = 3;
    pub const FAILED_TRANSMITTING_LIGHTING_MODE: u8 = 5;
    pub const CAPTURE_FAILURE: u8 = 7;
}

/// C: `CAM_capture_image()`. `lighting` is one of `d`, `m`, `n`, `s`.
pub async fn capture_image(path: &str, lighting: u8) -> Result<(), u8> {
    use capture_status::*;
    if !b"dmns".contains(&lighting) {
        log_message!(
            LogSystem::Boom,
            LogSeverity::Error,
            LogSink::ALL,
            "Error: Invalid lighting mode: {}",
            lighting as char
        );
        return Err(WRONG_INPUT);
    }
    if fs::with(|f| f.ensure_mounted()).is_err() {
        return Err(LFS_NOT_MOUNTED);
    }
    if fs::with(|f| f.write_file(path, b"START_CAM:\n")).is_err() {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Warning,
            NO_LOG_FILE,
            "Error opening / creating file: {}",
            path
        );
        power_off().await;
        return Err(LFS_FAILED_OPENING_CREATING_FILE);
    }
    log_message!(
        LogSystem::Lfs,
        LogSeverity::Normal,
        NO_LOG_FILE,
        "Opened image file: {}",
        path
    );

    let result = {
        let mut guard = uart::lock_rx(Port::Camera).await;
        match guard.as_mut() {
            None => Err(FAILED_TRANSMITTING_LIGHTING_MODE),
            Some(rx) => {
                uart::drain(Port::Camera, rx).await;
                if uart::write(Port::Camera, &[lighting]).is_err() {
                    log_message!(
                        LogSystem::Lfs,
                        LogSeverity::Error,
                        LogSink::ALL,
                        "Error sending camera command"
                    );
                    Err(FAILED_TRANSMITTING_LIGHTING_MODE)
                } else {
                    receive_image(path, rx).await.map_err(|_| CAPTURE_FAILURE)
                }
            }
        }
    };
    power_off().await;
    if let Err(e) = result {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Error,
            LogSink::ALL,
            "Error receiving camera image: Capture Code = {}",
            e
        );
    }
    result
}

/// Stream the camera's output into `path` until it goes quiet (C: `CAM_receive_image`).
async fn receive_image(path: &str, rx: &mut uart::Rx) -> Result<(), u8> {
    let start = Instant::now();
    let mut last_rx = start;
    let mut buf = [0u8; 4096];
    let mut pending = 0;
    let mut total = 0u32;
    loop {
        let n = uart::read_some(
            Port::Camera,
            rx,
            &mut buf[pending..],
            Duration::from_millis(100),
        )
        .await;
        if n > 0 {
            last_rx = Instant::now();
            pending += n;
        }
        let done = if start.elapsed() > RX_TOTAL_TIMEOUT {
            log_message!(
                LogSystem::Boom,
                LogSeverity::Debug,
                LogSink::ALL,
                "Camera receiving exceeded the 20000ms timeout. Breaking out of loop."
            );
            if total == 0 && pending == 0 {
                return Err(4);
            }
            true
        } else if start.elapsed() > Duration::from_millis(6000)
            && last_rx.elapsed() > Duration::from_millis(2000)
        {
            log_message!(
                LogSystem::Boom,
                LogSeverity::Debug,
                LogSink::ALL,
                "Camera hasn't written data in 2 seconds (assuming done). Breaking out of loop."
            );
            true
        } else {
            false
        };
        // Batch writes: each append reopens the file. The 16 KiB DMA ring absorbs the gaps.
        if pending > buf.len() - 1024 || (done && pending > 0) {
            match fs::with(|f| f.append_file(path, &buf[..pending])) {
                Ok(()) => total += pending as u32,
                Err(e) => log_message!(
                    LogSystem::Lfs,
                    LogSeverity::Warning,
                    NO_LOG_FILE,
                    "LFS error writing to img file: {}.",
                    e
                ),
            }
            pending = 0;
        }
        if done {
            break;
        }
    }
    log_message!(
        LogSystem::Boom,
        LogSeverity::Normal,
        NO_LOG_FILE,
        "Total camera write to file: {} bytes ({} sentences).",
        total,
        total / 67
    );
    Ok(())
}

/// C: `CAM_repeated_error_log_message()`.
pub fn repeated_error_log_message() {
    log_message!(
        LogSystem::Boom,
        LogSeverity::Error,
        LogSink::ALL,
        "If this repeatedly fails, do the following:\n1. Turn off the EPS channel for the camera.\n2. Wait a minute.\n3. Manually change the baudrate of the camera to 115200.\n4. Start the process again from camera_setup."
    );
}
