//! Testing telecommands. Port of `telecommands/testing_telecommand_defs.c`.

use waxsat_obc_telecommands::args::system::{DelayArgs, EchoBackArgs, EchoBackUint32Args};
use embassy_time::{Duration, Timer, block_for};
use serde::Serialize;

use super::{OwnedMessage, TcmdResult};
use crate::tcmd_err;

#[derive(Serialize)]
pub struct EchoBack<'a> {
    pub text: &'a str,
}

pub fn echo_back_args<'a>(args: &EchoBackArgs<'a>) -> TcmdResult<EchoBack<'a>> {
    Ok(EchoBack { text: args.text })
}

#[derive(Serialize)]
pub struct EchoBackUint32 {
    pub arg0: u32,
    pub arg1: u32,
    pub arg2: u32,
}

pub fn echo_back_uint32_args(a: &EchoBackUint32Args) -> TcmdResult<EchoBackUint32> {
    Ok(EchoBackUint32 {
        arg0: a.arg0,
        arg1: a.arg1,
        arg2: a.arg2,
    })
}

/// The C unit tests run on the host here (`cargo test`); on-target there is nothing to run.
pub fn run_all_unit_tests() -> TcmdResult<OwnedMessage> {
    Ok(OwnedMessage::new(format_args!(
        "Unit tests run on the host with `cargo test`; none are compiled into the firmware."
    )))
}

const MAX_DELAY_MS: u32 = 300_000;

/// Blocking delay (blocks the whole executor; useful for triggering the watchdog).
pub fn demo_blocking_delay(a: &DelayArgs) -> TcmdResult<OwnedMessage> {
    if a.delay_ms > MAX_DELAY_MS {
        return Err(tcmd_err!(1, "Delay too long. Must be <=300_000 ms."));
    }
    block_for(Duration::from_millis(u64::from(a.delay_ms)));
    Ok(OwnedMessage::new(format_args!(
        "Delayed for {} ms",
        a.delay_ms
    )))
}

/// Async delay (other tasks keep running).
pub async fn demo_os_delay(a: &DelayArgs) -> TcmdResult<OwnedMessage> {
    if a.delay_ms > MAX_DELAY_MS {
        return Err(tcmd_err!(1, "Delay too long. Must be <=300_000 ms."));
    }
    Timer::after_millis(u64::from(a.delay_ms)).await;
    Ok(OwnedMessage::new(format_args!(
        "Delayed for {} ms",
        a.delay_ms
    )))
}
