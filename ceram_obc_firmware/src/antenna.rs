//! Antenna deployment system on I2C2 (MCU A, 0x31) and I2C3 (MCU B, 0x32).
//! Port of `antenna_deploy_drivers/*.c`.

use ceram_obc_logic::antenna::DeploymentStatus;
use ceram_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use ceram_obc_logic::log_message;
use serde::Serialize;

use crate::i2c::{self, I2cError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Bus {
    A,
    B,
}

impl Bus {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "A" | "a" => Some(Self::A),
            "B" | "b" => Some(Self::B),
            _ => None,
        }
    }
    pub fn i2c(self) -> (&'static crate::shared::Shared<i2c::Bus>, u8) {
        match self {
            Self::A => (&i2c::I2C2, 0x31),
            Self::B => (&i2c::I2C3, 0x32),
        }
    }
}

/// C error codes: 1 = HAL_ERROR (or bad antenna number), 2 = HAL_BUSY.
pub type AntError = u8;

fn send(bus: Bus, cmd: &[u8]) -> Result<(), AntError> {
    let (b, addr) = bus.i2c();
    i2c::write(b, addr, cmd).map_err(|e| {
        log_message!(
            LogSystem::AntennaDeploy,
            LogSeverity::Error,
            LogSink::ALL,
            "I2C transmit failed: {:?}",
            e
        );
        if e == I2cError::Busy { 2 } else { 1 }
    })
}

fn get_response(bus: Bus, rx: &mut [u8]) -> Result<(), AntError> {
    let (b, addr) = bus.i2c();
    i2c::read(b, addr, rx).map_err(|e| {
        log_message!(
            LogSystem::AntennaDeploy,
            LogSeverity::Error,
            LogSink::ALL,
            "I2C read failed: {:?}",
            e
        );
        1
    })
}

fn antenna_cmd(base: u8, antenna: u8) -> Result<u8, AntError> {
    if !(1..=4).contains(&antenna) {
        log_message!(
            LogSystem::AntennaDeploy,
            LogSeverity::Error,
            LogSink::ALL,
            "Invalid choice for antenna: antenna must be between 1-4 inclusive."
        );
        return Err(1);
    }
    Ok(base + antenna - 1)
}

pub fn reset(bus: Bus) -> Result<(), AntError> {
    send(bus, &[0xAA])
}
pub fn arm_antenna_system(bus: Bus) -> Result<(), AntError> {
    send(bus, &[0xAD])
}
pub fn disarm_antenna_system(bus: Bus) -> Result<(), AntError> {
    send(bus, &[0xAC])
}
pub fn deploy_antenna(bus: Bus, antenna: u8, activation_time_s: u8) -> Result<(), AntError> {
    send(bus, &[antenna_cmd(0xA1, antenna)?, activation_time_s])
}
pub fn start_automated_sequential_deployment(
    bus: Bus,
    activation_time_s: u8,
) -> Result<(), AntError> {
    send(bus, &[0xA5, activation_time_s])
}
pub fn deploy_antenna_with_override(
    bus: Bus,
    antenna: u8,
    activation_time_s: u8,
) -> Result<(), AntError> {
    send(bus, &[antenna_cmd(0xBA, antenna)?, activation_time_s])
}
pub fn cancel_deployment_system_activation(bus: Bus) -> Result<(), AntError> {
    send(bus, &[0xA9])
}

/// Raw 10-bit temperature reading. (The C never filled in its result.)
pub fn measure_temp(bus: Bus) -> Result<u16, AntError> {
    send(bus, &[0xC0])?;
    let mut rx = [0u8; 2];
    get_response(bus, &mut rx)?;
    Ok(u16::from_le_bytes(rx))
}

pub fn report_deployment_status(bus: Bus) -> Result<DeploymentStatus, AntError> {
    send(bus, &[0xC3])?;
    let mut rx = [0u8; 2];
    get_response(bus, &mut rx)?;
    Ok(DeploymentStatus::from_bytes(rx))
}

pub fn report_antenna_deployment_activation_count(bus: Bus, antenna: u8) -> Result<u8, AntError> {
    send(bus, &[antenna_cmd(0xB0, antenna)?])?;
    let mut rx = [0u8; 1];
    get_response(bus, &mut rx)?;
    Ok(rx[0])
}

/// Cumulative activation time in ms (the system reports 50 ms units). (The C never filled in
/// its result.)
pub fn get_antenna_deployment_activation_time_ms(bus: Bus, antenna: u8) -> Result<u32, AntError> {
    send(bus, &[antenna_cmd(0xB4, antenna)?])?;
    let mut rx = [0u8; 2];
    get_response(bus, &mut rx)?;
    Ok(u32::from(u16::from_le_bytes(rx)) * 50)
}
