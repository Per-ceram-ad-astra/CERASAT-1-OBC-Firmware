//! STM32 independent watchdog (IWDG). Port of `stm32/stm32_watchdog.c`.
//!
//! Configured like the C firmware: ~16 s timeout, and a window so that petting more often than
//! every ~200 ms also resets the MCU.

use core::sync::atomic::{AtomicU32, Ordering};

use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping;
use embassy_stm32::wdg::IndependentWatchdog;

use crate::shared::Shared;

pub static WATCHDOG: Shared<IndependentWatchdog<'static, embassy_stm32::peripherals::IWDG>> =
    Shared::uninit();

pub static UPTIME_LAST_PET_MS: AtomicU32 = AtomicU32::new(0);
pub static TOTAL_PETS_SINCE_BOOT: AtomicU32 = AtomicU32::new(0);

/// Timeout: prescaler 256, reload 2000 at 32 kHz LSI.
pub const TIMEOUT_US: u32 = 16_000_000;
/// Reload is only allowed once the counter is below this (C: `hiwdg.Init.Window = 1975`).
const WINDOW: u16 = 1975;

/// Start the watchdog (it cannot be stopped after this).
pub fn start(mut wdg: IndependentWatchdog<'static, embassy_stm32::peripherals::IWDG>) {
    wdg.unleash();
    let iwdg = embassy_stm32::pac::IWDG;
    iwdg.kr()
        .write(|w| w.set_key(embassy_stm32::pac::iwdg::vals::Key::ENABLE)); // Unlock registers.
    // Writing WINR also reloads the counter.
    iwdg.winr().write(|w| w.set_win(WINDOW));
    WATCHDOG.init(wdg);
    UPTIME_LAST_PET_MS.store(timekeeping::uptime_ms(), Ordering::Relaxed);
}

/// C: `STM32_pet_watchdog()`.
pub fn pet() {
    let _ = WATCHDOG.try_with(|w| w.pet());
    let now = timekeeping::uptime_ms();
    #[allow(clippy::cast_possible_wrap)]
    let since_last = now.wrapping_sub(UPTIME_LAST_PET_MS.swap(now, Ordering::Relaxed)) as i32;
    TOTAL_PETS_SINCE_BOOT.fetch_add(1, Ordering::Relaxed);
    if since_last > 15000 {
        log_message!(
            LogSystem::Obc,
            LogSeverity::Warning,
            LogSink::ALL,
            "STM32 watchdog petting took a long time: {} ms since last pet (>15 sec)",
            since_last
        );
    } else if since_last < 240 {
        log_message!(
            LogSystem::Obc,
            LogSeverity::Debug,
            LogSink::ALL,
            "STM32 watchdog petting took a short time: {} ms since last pet (<240ms)",
            since_last
        );
    }
}

/// Pet only if it is safe to do so (outside the window guard), for long-running operations.
pub fn pet_if_due() {
    if timekeeping::uptime_ms().wrapping_sub(UPTIME_LAST_PET_MS.load(Ordering::Relaxed)) > 250 {
        pet();
    }
}
