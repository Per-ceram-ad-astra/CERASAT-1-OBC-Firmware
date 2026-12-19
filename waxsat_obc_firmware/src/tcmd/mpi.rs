//! MPI telecommands. Port of `telecommands/mpi_telecommand_defs.c`.

use waxsat_obc_telecommands::args::mpi::*;
use embassy_time::Timer;
use serde::Serialize;

use super::{Hex, Message, OwnedMessage, Response, TcmdError, TcmdResult, parse_hex, respond};
use crate::mpi::{self, StopReason, TransceiverState};
use crate::{tcmd_err, uart};

pub async fn mpi_send_command_get_response_hex(
    a: &MpiSendCommandArgs<'_>,
    out: &mut Response,
) -> u8 {
    #[derive(Serialize)]
    struct R<'a> {
        response_hex: Hex<'a>,
    }
    let mut tx = [0u8; 256];
    let mut rx = [0u8; 256];
    let r: TcmdResult<usize> = async {
        let cmd = parse_hex(a.command_hex, &mut tx)
            .map_err(|_| tcmd_err!(1, "Invalid hex argument received"))?;
        if cmd.len() < 3 {
            return Err(tcmd_err!(7, "MPI command insufficent command length"));
        }
        let n = mpi::send_command_get_response(cmd, &mut rx)
            .await
            .map_err(|e| tcmd_err!(e.tcmd_code(), "MPI exchange failed: {:?}", e))?;
        mpi::validate_command_response(cmd[2], &rx[..n]).map_err(|e| {
            let mut te = TcmdError::new(
                e.tcmd_code(),
                format_args!("MPI response invalid ({:?}): ", e),
            );
            let _ = waxsat_obc_telecommands::hex::encode_to(
                &mut waxsat_obc_logic::log::TruncatingWriter(&mut te.message),
                &rx[..n],
                " ",
            );
            te
        })?;
        Ok(n)
    }
    .await;
    respond(
        out,
        r.map(|n| R {
            response_hex: Hex(&rx[..n]),
        }),
    )
}

pub async fn mpi_demo_tx_to_mpi() -> TcmdResult<Message<'static>> {
    mpi::set_transceiver_state(TransceiverState::Mosi);
    Timer::after_millis(100).await;
    let msg = [
        0x0c, 0xff, 0xff, 0x0c, 0x00, 0x00, b'u', b'u', b'u', b'u', 0x00,
    ];
    let r = uart::write(uart::Port::Mpi, &msg);
    mpi::set_transceiver_state(TransceiverState::Inactive);
    r.map_err(|e| tcmd_err!(1, "Error during UART transmit to MPI: {:?}.", e))?;
    Ok(Message {
        message: "Sent message to MPI.",
    })
}

pub fn mpi_set_transceiver_mode(a: &MpiSetTransceiverModeArgs<'_>) -> TcmdResult<Message<'static>> {
    let (state, message) = if a.mode.eq_ignore_ascii_case("MISO") {
        (
            TransceiverState::Miso,
            "Did set MPI transceiver to MISO (OBC<--MPI).",
        )
    } else if a.mode.eq_ignore_ascii_case("MOSI") {
        (
            TransceiverState::Mosi,
            "Did set MPI transceiver to MOSI (OBC-->MPI).",
        )
    } else if a.mode.eq_ignore_ascii_case("DUPLEX") {
        (
            TransceiverState::Duplex,
            "Did set MPI transceiver to DUPLEX (OBC<->MPI).",
        )
    } else {
        (TransceiverState::Inactive, "Disabled MPI transceiver.")
    };
    mpi::set_transceiver_state(state);
    Ok(Message { message })
}

pub async fn mpi_enable_active_mode(a: &MpiEnableActiveModeArgs<'_>) -> TcmdResult<OwnedMessage> {
    mpi::enable_active_mode(a.file_path)
        .await
        .map_err(|e| tcmd_err!(e, "MPI enable active mode Failed! Error Code: {}", e))?;
    Ok(OwnedMessage::new(format_args!(
        "MPI active mode enabled, recording to {}.",
        a.file_path
    )))
}

pub async fn mpi_disable_active_mode() -> TcmdResult<Message<'static>> {
    mpi::disable_active_mode(StopReason::Telecommand)
        .await
        .map_err(|e| tcmd_err!(e, "MPI disable active mode Failed! Error Code: {}", e))?;
    Ok(Message {
        message: "MPI active mode disabled.",
    })
}
