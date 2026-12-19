//! The four I2C buses (blocking, as in the C HAL usage).
//!
//! - I2C1: satellite stack (AX100 radio, ADCS, ...)
//! - I2C2: antenna deployment MCU A
//! - I2C3: antenna deployment MCU B
//! - I2C4: OBC temperature sensor

use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use serde::Serialize;

use crate::shared::Shared;

pub type Bus = I2c<'static, Blocking, i2c::Master>;

pub static I2C1: Shared<Bus> = Shared::uninit();
pub static I2C2: Shared<Bus> = Shared::uninit();
pub static I2C3: Shared<Bus> = Shared::uninit();
pub static I2C4: Shared<Bus> = Shared::uninit();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum I2cError {
    /// Bus in use by an outer call (C: `HAL_BUSY`).
    Busy,
    /// No ACK / bus error / timeout (C: `HAL_ERROR`/`HAL_TIMEOUT`).
    Hardware,
}

/// Look up a bus by number (1-4).
pub fn bus(n: u8) -> Option<&'static Shared<Bus>> {
    match n {
        1 => Some(&I2C1),
        2 => Some(&I2C2),
        3 => Some(&I2C3),
        4 => Some(&I2C4),
        _ => None,
    }
}

pub fn write(bus: &Shared<Bus>, addr: u8, data: &[u8]) -> Result<(), I2cError> {
    bus.try_with(|b| b.blocking_write(addr, data).map_err(|_| I2cError::Hardware))
        .unwrap_or(Err(I2cError::Busy))
}

pub fn read(bus: &Shared<Bus>, addr: u8, buf: &mut [u8]) -> Result<(), I2cError> {
    bus.try_with(|b| b.blocking_read(addr, buf).map_err(|_| I2cError::Hardware))
        .unwrap_or(Err(I2cError::Busy))
}

pub fn write_read(
    bus: &Shared<Bus>,
    addr: u8,
    data: &[u8],
    buf: &mut [u8],
) -> Result<(), I2cError> {
    bus.try_with(|b| {
        b.blocking_write_read(addr, data, buf)
            .map_err(|_| I2cError::Hardware)
    })
    .unwrap_or(Err(I2cError::Busy))
}

/// Probe an address with an empty write (C: `HAL_I2C_IsDeviceReady`).
pub fn is_device_ready(bus: &Shared<Bus>, addr: u8) -> bool {
    write(bus, addr, &[]).is_ok()
}

/// Result of probing one address (C: `HAL_StatusTypeDef` from `HAL_I2C_IsDeviceReady`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ProbeState {
    #[serde(rename = "OK")]
    Ok,
    #[serde(rename = "ERROR")]
    Error,
    #[serde(rename = "BUSY")]
    Busy,
    #[serde(rename = "TIMEOUT")]
    Timeout,
}

/// Probe an address up to 3 times (C: `I2C_scan_number_of_trials`), returning the last state.
pub fn probe(bus: &Shared<Bus>, addr: u8) -> ProbeState {
    let mut state = ProbeState::Error;
    for _ in 0..3 {
        state = match bus.try_with(|b| b.blocking_write(addr, &[])) {
            None => ProbeState::Busy,
            Some(Ok(())) => return ProbeState::Ok,
            Some(Err(i2c::Error::Timeout)) => ProbeState::Timeout,
            Some(Err(_)) => ProbeState::Error,
        };
    }
    state
}
