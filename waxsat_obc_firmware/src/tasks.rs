//! The core tasks. Port of `rtos_tasks/rtos_tasks.c` and `rtos_tasks_rx_telecommands.c`.

use waxsat_obc_logic::config;
use waxsat_obc_logic::kiss::{KissDecoder, telecommand_text_from_frame};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping;
use waxsat_obc_telecommands::TCMD_MAX_FULL_LENGTH;
use core::sync::atomic::Ordering;
use embassy_time::{Duration, Instant, Timer};

use crate::tcmd::Response;
use crate::uart::{self, Port, Rx};
use crate::{executor, obc, state, watchdog};

fn period_ms(v: u32, fallback: u32) -> u64 {
    u64::from(if v > 0 { v } else { fallback })
}

/// C: `TASK_DEBUG_print_heartbeat`.
#[embassy_executor::task]
pub async fn heartbeat() {
    log_message!(
        LogSystem::Obc,
        LogSeverity::Normal,
        LogSink::ALL,
        "TASK_DEBUG_print_heartbeat() -> started (booted)."
    );
    log_message!(
        LogSystem::Obc,
        LogSeverity::Normal,
        LogSink::ALL,
        "Reset reason: {}.",
        obc::get_reset_cause().name()
    );
    loop {
        Timer::after_millis(period_ms(config::TASK_heartbeat_period_ms.get(), 1000)).await;
        if config::TASK_heartbeat_period_ms.get() > 0 {
            log_message!(
                LogSystem::Obc,
                LogSeverity::Normal,
                LogSink::ALL,
                "Heartbeat: Datetime: {}, Uptime: {} ms",
                timekeeping::get_current_utc_datetime_str().as_str(),
                timekeeping::uptime_ms()
            );
        }
    }
}

/// Discard a partial line if no byte arrives for this long (C: 100 ms).
const UMBILICAL_PARTIAL_LINE_TIMEOUT: Duration = Duration::from_millis(100);

/// C: `TASK_handle_uart_telecommands`. Lines are newline-terminated.
#[embassy_executor::task]
pub async fn handle_uart_telecommands(mut rx: Rx) {
    let mut line: heapless::Vec<u8, TCMD_MAX_FULL_LENGTH> = heapless::Vec::new();
    let mut overflowed = false;
    let mut last_rx = Instant::now();
    let mut buf = [0u8; 128];
    loop {
        let n = uart::read_some(Port::Debug, &mut rx, &mut buf, Duration::from_millis(50)).await;
        if n == 0 {
            if !line.is_empty() && last_rx.elapsed() > UMBILICAL_PARTIAL_LINE_TIMEOUT {
                log_message!(
                    LogSystem::Telecommand,
                    LogSeverity::Error,
                    LogSink::ALL,
                    "Received incomplete telecommand. Discarding incomplete telecommand: '{}'",
                    core::str::from_utf8(&line).unwrap_or("<non-UTF-8>")
                );
                line.clear();
                overflowed = false;
            }
            continue;
        }
        last_rx = Instant::now();
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if overflowed {
                    log_message!(
                        LogSystem::Telecommand,
                        LogSeverity::Error,
                        LogSink::ALL,
                        "Telecommand too long. Discarding."
                    );
                } else if !line.is_empty() {
                    match core::str::from_utf8(&line) {
                        Ok(s) => executor::parse_and_enqueue(s),
                        Err(_) => log_message!(
                            LogSystem::Telecommand,
                            LogSeverity::Error,
                            LogSink::ALL,
                            "Telecommand is not valid UTF-8."
                        ),
                    }
                }
                line.clear();
                overflowed = false;
            } else if line.push(b).is_err() {
                if !overflowed {
                    uart::track_buffer_full(Port::Debug);
                }
                overflowed = true;
            }
        }
    }
}

/// C: `TASK_handle_ax100_kiss_telecommands`.
#[embassy_executor::task]
pub async fn handle_ax100_kiss_telecommands(mut rx: Rx) {
    let mut decoder = KissDecoder::new();
    let mut buf = [0u8; 128];
    loop {
        let n = uart::read_some(Port::Ax100, &mut rx, &mut buf, Duration::from_secs(1)).await;
        for &b in &buf[..n] {
            let Some(frame) = decoder.push(b) else {
                continue;
            };
            handle_kiss_frame(&frame);
        }
    }
}

fn handle_kiss_frame(frame: &[u8]) {
    if frame.len() < 6 {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Error,
            LogSink::ALL,
            "Received too short of telecommand. Discarding incomplete telecommand."
        );
        return;
    }
    let Some(text) = telecommand_text_from_frame(frame) else {
        return;
    };
    let Ok(text) = core::str::from_utf8(text) else {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Error,
            LogSink::ALL,
            "AX100 telecommand is not valid UTF-8. Discarding."
        );
        return;
    };
    let require_sha = config::TCMD_require_valid_sha256.get() != 0;
    match waxsat_obc_telecommands::parse_telecommand_line(text, require_sha, crate::crypto::sha256) {
        Ok(parsed) => {
            if executor::add_to_agenda(&parsed).is_ok() {
                state::AX100_UPTIME_AT_LAST_RECEIVED_KISS_TCMD_MS
                    .store(timekeeping::uptime_ms(), Ordering::Relaxed);
            }
        }
        Err(e) => executor::log_parse_error(e),
    }
}

/// C: `TASK_execute_telecommands`. Also pets the watchdog.
#[embassy_executor::task]
pub async fn execute_telecommands() {
    static RESPONSE: static_cell::ConstStaticCell<Response> =
        static_cell::ConstStaticCell::new(Response::new());
    let out = RESPONSE.take();
    const PET_PERIOD_MS: u64 = 250;
    Timer::after_millis(PET_PERIOD_MS * 2).await;
    loop {
        watchdog::pet();
        let last_pet = timekeeping::uptime_ms();
        for _ in 0..config::TCMD_max_consecutive_burst_execution_size.get() {
            let now = timekeeping::get_current_unix_epoch_time_ms();
            let Some(slot) = executor::with_agenda(|a| a.next_slot_to_execute(now)) else {
                break;
            };
            executor::execute_in_agenda(slot, out).await;
            if timekeeping::uptime_ms().wrapping_sub(last_pet) > 4000 {
                break;
            }
            Timer::after_millis(1).await;
        }
        Timer::after_millis(PET_PERIOD_MS).await;
    }
}
