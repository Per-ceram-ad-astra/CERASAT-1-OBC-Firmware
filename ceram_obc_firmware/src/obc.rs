//! OBC board systems: external LED, RBF switch, temperature sensor, VBAT ADC, reset cause, reboot.
//!
//! Port of `obc_systems/*` and `stm32/stm32_reboot_reason.c`.

use core::sync::atomic::{AtomicU8, Ordering};

use embassy_stm32::adc::{Adc, SampleTime};
use embassy_stm32::gpio::{Input, Output};
use embassy_stm32::peripherals::{ADC1, PC2};
use embassy_time::{Duration, Timer};
use serde::Serialize;

use crate::i2c;
use crate::shared::Shared;

pub struct Pins {
    /// Devkit LD2 (PB7) and GP1 (PE2): driven together as the "external LED".
    pub led_devkit: Output<'static>,
    pub led_gp1: Output<'static>,
    /// PB14: low = flying (RBF removed).
    pub rbf: Input<'static>,
}

pub static PINS: Shared<Pins> = Shared::uninit();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum RbfState {
    #[serde(rename = "BENCH")]
    Bench = 0,
    #[serde(rename = "FLYING")]
    Flying = 1,
}

/// C: `OBC_get_rbf_state()`. (The C code treats a HIGH pin as FLYING, despite the pin name.)
pub fn get_rbf_state() -> RbfState {
    match PINS.try_with(|p| p.rbf.is_high()) {
        Some(true) => RbfState::Flying,
        _ => RbfState::Bench,
    }
}

/// C: `OBC_set_external_led()`.
pub fn set_external_led(enabled: bool) {
    let _ = PINS.try_with(|p| {
        p.led_devkit.set_level(enabled.into());
        p.led_gp1.set_level(enabled.into());
    });
}

// ------------------------------------------------------------------- temperature sensor (I2C4)

const TEMP_SENSOR_ADDR: u8 = 0x48;
const TEMP_REG: u8 = 0x00;
const CONFIG_REG: u8 = 0x01;
/// C: `OBC_TEMP_SENSOR_ERROR_TEMPERATURE_CC`.
pub const TEMP_ERROR_CC: i32 = 99999;

/// Current precision (9-12 bits). C: the precision globals.
static TEMP_PRECISION_BITS: AtomicU8 = AtomicU8::new(10);

/// Conversion delay for a precision, in ms; `None` if invalid.
pub const fn temp_conversion_delay_ms(bits: u8) -> Option<u32> {
    match bits {
        9 => Some(150),
        10 => Some(300),
        11 => Some(600),
        12 => Some(1200),
        _ => None,
    }
}

/// Scaling factor of `read_temperature_raw()` for a precision (10^(bits-8)).
pub const fn temp_scaling_factor(bits: u8) -> u32 {
    10u32.pow((bits - 8) as u32)
}

/// Convert the raw register to degrees C times the scaling factor of the precision.
pub fn temp_convert_raw(raw: [u8; 2], bits: u8) -> i32 {
    let val = i16::from_be_bytes(raw) >> (16 - bits);
    let coefficient = 1i32 << (bits - 8);
    #[allow(clippy::cast_possible_wrap)]
    let scale = temp_scaling_factor(bits) as i32;
    i32::from(val) * scale / coefficient
}

/// C: `OBC_TEMP_SENSOR_set_temp_precision()`. Returns (conversion delay ms, scaling factor).
pub fn temp_set_precision(bits: u8) -> Result<(u32, u32), u8> {
    let delay = temp_conversion_delay_ms(bits).ok_or(2u8)?;
    TEMP_PRECISION_BITS.store(bits, Ordering::Relaxed);
    i2c::write(&i2c::I2C4, TEMP_SENSOR_ADDR, &[CONFIG_REG, (bits - 9) << 5]).map_err(|_| 1u8)?;
    Ok((delay, temp_scaling_factor(bits)))
}

/// C: `OBC_TEMP_SENSOR_get_temp_precision()`: the 0..3 field of the config register.
pub fn temp_get_precision() -> Result<u8, u8> {
    let mut b = [0u8];
    i2c::write_read(&i2c::I2C4, TEMP_SENSOR_ADDR, &[CONFIG_REG], &mut b).map_err(|_| 1u8)?;
    Ok((b[0] & 0x60) >> 5)
}

/// C: `OBC_TEMP_SENSOR_read_temperature()`: degrees C times the precision's scaling factor.
pub fn temp_read_temperature() -> Result<i32, u8> {
    let mut b = [0u8; 2];
    i2c::write_read(&i2c::I2C4, TEMP_SENSOR_ADDR, &[TEMP_REG], &mut b).map_err(|_| 2u8)?;
    Ok(temp_convert_raw(
        b,
        TEMP_PRECISION_BITS.load(Ordering::Relaxed),
    ))
}

/// C: `OBC_TEMP_SENSOR_get_temperature_cC()`. Returns `TEMP_ERROR_CC` on failure.
pub async fn temp_get_temperature_cc() -> i32 {
    let Ok((delay_ms, _)) = temp_set_precision(10) else {
        return TEMP_ERROR_CC;
    };
    Timer::after(Duration::from_millis(u64::from(delay_ms))).await;
    temp_read_temperature().unwrap_or(TEMP_ERROR_CC) // 10-bit scale is already cC.
}

// ------------------------------------------------------------------- VBAT ADC (PC2)

pub struct VbatAdc {
    pub adc: Adc<'static, ADC1>,
    pub pin: embassy_stm32::Peri<'static, PC2>,
}

pub static VBAT_ADC: Shared<VbatAdc> = Shared::uninit();

/// C: `OBC_read_vbat_with_adc_mV()`. Battery voltage in mV (11:1 divider applied), -9999 on error.
pub fn read_vbat_with_adc_mv() -> i16 {
    let Some(raw) = VBAT_ADC.try_with(|a| a.adc.blocking_read(&mut a.pin, SampleTime::CYCLES640_5))
    else {
        return -9999;
    };
    // 3300 mV / 4095 per step, times the 11:1 divider.
    #[allow(clippy::cast_possible_truncation)]
    let mv = (u32::from(raw) * 3300 * 11 / 4095) as i16;
    mv
}

// ------------------------------------------------------------------- reset cause / reboot

/// Values match the C `STM32_reset_cause_t` (sent in the beacon).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ResetCause {
    Unknown,
    LowPower,
    WindowWatchdog,
    IndependentWatchdog,
    Software,
    ExternalPin,
    Brownout,
    OptionByteLoader,
    Firewall,
}

impl ResetCause {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::LowPower => "LOW_POWER_RESET",
            Self::WindowWatchdog => "WINDOW_WATCHDOG_RESET",
            Self::IndependentWatchdog => "INDEPENDENT_WATCHDOG",
            Self::Software => "SOFTWARE_RESET",
            Self::ExternalPin => "EXTERNAL_RESET_PIN",
            Self::Brownout => "BROWNOUT_RESET",
            Self::OptionByteLoader => "OPTION_BYTE_LOADER_RESET",
            Self::Firewall => "FIREWALL_RESET",
        }
    }
}

static RESET_CAUSE: Shared<Option<ResetCause>> = Shared::new(None);

/// C: `STM32_get_reset_cause()`. Reads and clears the RCC flags on the first call.
pub fn get_reset_cause() -> ResetCause {
    RESET_CAUSE
        .try_with(|cached| {
            *cached.get_or_insert_with(|| {
                let rcc = embassy_stm32::pac::RCC;
                let csr = rcc.csr().read();
                let cause = if csr.lpwrrstf() {
                    ResetCause::LowPower
                } else if csr.wwdgrstf() {
                    ResetCause::WindowWatchdog
                } else if csr.iwdgrstf() {
                    ResetCause::IndependentWatchdog
                } else if csr.sftrstf() {
                    ResetCause::Software
                } else if csr.borrstf() {
                    ResetCause::Brownout
                } else if csr.pinrstf() {
                    ResetCause::ExternalPin
                } else if csr.oblrstf() {
                    ResetCause::OptionByteLoader
                } else if csr.fwrstf() {
                    ResetCause::Firewall
                } else {
                    ResetCause::Unknown
                };
                rcc.csr().modify(|w| w.set_rmvf(true));
                cause
            })
        })
        .unwrap_or(ResetCause::Unknown)
}

/// C: `TCMDEXEC_reboot()` body: flush logs, unmount, reset.
pub async fn reboot() -> ! {
    crate::fs::flush_log_buffer();
    Timer::after_millis(500).await;
    let _ = crate::fs::ensure_unmounted();
    Timer::after_millis(100).await;
    cortex_m::peripheral::SCB::sys_reset();
}

/// The core clock frequency (C: `SystemCoreClock`). Set by `main` after clock config.
pub static SYS_CLOCK_HZ: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(16_000_000);

pub fn sys_clock_hz() -> u32 {
    SYS_CLOCK_HZ.load(Ordering::Relaxed)
}
