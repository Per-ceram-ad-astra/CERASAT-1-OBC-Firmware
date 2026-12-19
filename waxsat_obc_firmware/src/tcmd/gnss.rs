//! GNSS telecommands. Port of `telecommands/gnss_telecommand_defs.c`.

use waxsat_obc_telecommands::args::gnss::*;
use serde::Serialize;

use super::{Hex, Message, Response, TcmdResult, respond};
use crate::{gnss, tcmd_err};

const RX_MAX: usize = 512;

/// Send `cmd` plus a newline; returns the response length in `rx`.
async fn send(cmd: &str, rx: &mut [u8; RX_MAX], remove_nulls: bool) -> TcmdResult<usize> {
    let mut line: heapless::Vec<u8, 130> = heapless::Vec::new();
    line.extend_from_slice(cmd.as_bytes())
        .map_err(|_| tcmd_err!(1, "Command too long (max 128 chars)"))?;
    let _ = line.push(b'\n');
    gnss::send_cmd_get_response(&line, rx, remove_nulls)
        .await
        .map_err(|e| tcmd_err!(e, "GNSS_send_cmd_get_response failed -> {}", e))
}

#[derive(Serialize)]
struct AsciiResponse<'a> {
    response: &'a str,
}

#[derive(Serialize)]
struct HexResponse<'a> {
    response_hex: Hex<'a>,
}

pub async fn gnss_send_cmd_ascii(a: &GnssSendCmdArgs<'_>, out: &mut Response) -> u8 {
    let mut rx = [0u8; RX_MAX];
    match send(a.cmd, &mut rx, true).await {
        Ok(n) => {
            // shortcut: non-UTF-8 responses are sent as "?"; use the _hex variant for raw bytes.
            let text = core::str::from_utf8(&rx[..n]).unwrap_or("?");
            respond(out, Ok(AsciiResponse { response: text }))
        }
        Err(e) => respond::<()>(out, Err(e)),
    }
}

pub async fn gnss_send_cmd_ascii_get_response_hex(
    a: &GnssSendCmdArgs<'_>,
    out: &mut Response,
) -> u8 {
    let mut rx = [0u8; RX_MAX];
    match send(a.cmd, &mut rx, false).await {
        Ok(n) => respond(
            out,
            Ok(HexResponse {
                response_hex: Hex(&rx[..n]),
            }),
        ),
        Err(e) => respond::<()>(out, Err(e)),
    }
}

pub async fn gnss_enable_firehose_storage_mode(
    a: &GnssFirehoseArgs<'_>,
) -> TcmdResult<Message<'static>> {
    gnss::enable_firehose_storage_mode(a.file_path)
        .await
        .map_err(|e| tcmd_err!(e, "GNSS firehose storage enable failed! Error Code: {}", e))?;
    Ok(Message {
        message: "GNSS firehose storage mode enabled",
    })
}

pub async fn gnss_disable_firehose_storage_mode() -> TcmdResult<Message<'static>> {
    gnss::disable_firehose_storage_mode("TCMD")
        .await
        .map_err(|e| tcmd_err!(e, "GNSS firehose storage disable failed! Error Code: {}", e))?;
    Ok(Message {
        message: "GNSS firehose storage mode disabled",
    })
}
