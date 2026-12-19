//! Antenna deployment telecommands. Port of `telecommands/antenna_telecommand_defs.c`.

use waxsat_obc_logic::antenna::{DeploymentStatus, raw_temp_to_cc};
use waxsat_obc_telecommands::args::antenna::*;
use serde::Serialize;

use super::{Message, OwnedMessage, TcmdResult};
use crate::antenna::{self, AntError, Bus};
use crate::tcmd_err;

fn bus(s: &str) -> TcmdResult<Bus> {
    Bus::from_str(s).ok_or_else(|| tcmd_err!(1, "Invalid choice for i2c bus: {} (use A or B)", s))
}

fn check_antenna(a: u8) -> TcmdResult<()> {
    if (1..=4).contains(&a) {
        Ok(())
    } else {
        Err(tcmd_err!(
            4,
            "Error: Antenna number provided is not between 1-4 inclusive."
        ))
    }
}

fn err(e: AntError) -> super::TcmdError {
    tcmd_err!(e, "Error: {}", e)
}

pub fn ant_reset(a: &AntBusArgs<'_>) -> TcmdResult<Message<'static>> {
    antenna::reset(bus(a.bus)?).map_err(err)?;
    Ok(Message {
        message: "Success reseting antenna deployment system",
    })
}

pub fn ant_arm_antenna_system(a: &AntBusArgs<'_>) -> TcmdResult<Message<'static>> {
    antenna::arm_antenna_system(bus(a.bus)?).map_err(err)?;
    Ok(Message { message: "Success" })
}

pub fn ant_disarm_antenna_system(a: &AntBusArgs<'_>) -> TcmdResult<Message<'static>> {
    antenna::disarm_antenna_system(bus(a.bus)?)
        .map_err(|e| tcmd_err!(e, "Error disarming antenna system: {}", e))?;
    Ok(Message {
        message: "Success, antenna system disarmed",
    })
}

pub fn ant_deploy_antenna(a: &AntDeployArgs<'_>) -> TcmdResult<OwnedMessage> {
    let b = bus(a.bus)?;
    check_antenna(a.antenna)?;
    antenna::deploy_antenna(b, a.antenna, a.activation_time_sec).map_err(err)?;
    Ok(OwnedMessage::new(format_args!(
        "Success: antenna {} deployment in progress.",
        a.antenna
    )))
}

pub fn ant_start_automated_antenna_deployment(
    a: &AntAutoDeployArgs<'_>,
) -> TcmdResult<Message<'static>> {
    antenna::start_automated_sequential_deployment(bus(a.bus)?, a.activation_time_sec)
        .map_err(err)?;
    Ok(Message {
        message: "Success: automated sequential antenna deployment initiated.",
    })
}

pub fn ant_deploy_antenna_with_override(a: &AntDeployArgs<'_>) -> TcmdResult<OwnedMessage> {
    let b = bus(a.bus)?;
    check_antenna(a.antenna)?;
    antenna::deploy_antenna_with_override(b, a.antenna, a.activation_time_sec).map_err(err)?;
    Ok(OwnedMessage::new(format_args!(
        "Success: antenna {} deployment in progress.",
        a.antenna
    )))
}

pub fn ant_cancel_deployment_system_activation(a: &AntBusArgs<'_>) -> TcmdResult<Message<'static>> {
    antenna::cancel_deployment_system_activation(bus(a.bus)?)
        .map_err(|e| tcmd_err!(e, "Error: failed to cancel deployment"))?;
    Ok(Message {
        message: "Success: antenna deployment canceled.",
    })
}

#[derive(Serialize)]
pub struct AntTemp {
    raw: u16,
    temperature_cC: i16,
}

pub fn ant_measure_temp(a: &AntBusArgs<'_>) -> TcmdResult<AntTemp> {
    let raw = antenna::measure_temp(bus(a.bus)?).map_err(err)?;
    Ok(AntTemp {
        raw,
        temperature_cC: raw_temp_to_cc(raw),
    })
}

pub fn ant_report_deployment_status(a: &AntBusArgs<'_>) -> TcmdResult<DeploymentStatus> {
    antenna::report_deployment_status(bus(a.bus)?)
        .map_err(|e| tcmd_err!(e, "Error: failed to report status."))
}

#[derive(Serialize)]
pub struct ActivationCount {
    antenna: u8,
    deployment_count: u8,
}

pub fn ant_report_antenna_deployment_activation_count(
    a: &AntAntennaArgs<'_>,
) -> TcmdResult<ActivationCount> {
    let b = bus(a.bus)?;
    check_antenna(a.antenna)?;
    let deployment_count = antenna::report_antenna_deployment_activation_count(b, a.antenna)
        .map_err(|e| tcmd_err!(e, "Error reporting antenna deployment count: {}", e))?;
    Ok(ActivationCount {
        antenna: a.antenna,
        deployment_count,
    })
}

#[derive(Serialize)]
pub struct ActivationTime {
    antenna: u8,
    activation_time_ms: u32,
}

pub fn ant_report_antenna_deployment_activation_time(
    a: &AntAntennaArgs<'_>,
) -> TcmdResult<ActivationTime> {
    let b = bus(a.bus)?;
    check_antenna(a.antenna)?;
    let activation_time_ms = antenna::get_antenna_deployment_activation_time_ms(b, a.antenna)
        .map_err(|e| {
            tcmd_err!(
                e,
                "Error reporting antenna deployment activation time: {}",
                e
            )
        })?;
    Ok(ActivationTime {
        antenna: a.antenna,
        activation_time_ms,
    })
}
