//! Comms telecommands. Port of `telecommands/comms_telecommand_defs.c`.

use waxsat_obc_logic::littlefs::LfsError;
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_telecommands::args::comms::*;
use serde::Serialize;

use super::{Message, OwnedMessage, TcmdResult, parse_hex};
use crate::comms::{self, RfSwitchMode};
use crate::tcmd_err;

/// C maps LFS errors to code 10 and logical errors to 11.
fn lfs_or_logic(r: Result<(), Option<LfsError>>, what: &str) -> TcmdResult<()> {
    r.map_err(|e| match e {
        Some(e) => tcmd_err!(10, "{} failed (LFS error): {}", what, e),
        None => tcmd_err!(11, "{} failed (logical error)", what),
    })
}

pub fn comms_set_rf_switch_control_mode(
    a: &CommsSetRfSwitchControlModeArgs<'_>,
) -> TcmdResult<OwnedMessage> {
    let mode = RfSwitchMode::from_str(a.mode)
        .ok_or_else(|| tcmd_err!(1, "Error: Invalid RF switch control mode."))?;
    log_message!(
        LogSystem::UhfRadio,
        LogSeverity::Debug,
        LogSink::ALL,
        "RF switch control mode update: {} -> {}",
        comms::rf_switch_mode().name(),
        mode.name()
    );
    comms::set_rf_switch_mode(mode);
    let forced = match mode {
        RfSwitchMode::ForceAnt1 => Some(1),
        RfSwitchMode::ForceAnt2 => Some(2),
        _ => None,
    };
    if let Some(ant) = forced {
        comms::set_rf_switch_state(ant);
    }
    Ok(OwnedMessage::new(format_args!(
        "RF switch control mode set to {} ({}).",
        mode.name(),
        if forced.is_some() {
            "and switch set"
        } else {
            "switch not updated yet"
        }
    )))
}

#[derive(Serialize)]
pub struct RfSwitchInfo {
    rf_switch_control_mode: &'static str,
    active_antenna: u8,
    /// `null` if the ADCS couldn't be read.
    adcs_suggestion_normal: Option<u8>,
    adcs_suggestion_flipped: Option<u8>,
}

pub async fn comms_get_rf_switch_info() -> TcmdResult<RfSwitchInfo> {
    let ant = comms::find_optimal_antenna_using_adcs().await;
    Ok(RfSwitchInfo {
        rf_switch_control_mode: comms::rf_switch_mode().name(),
        active_antenna: comms::active_rf_switch_antenna(),
        adcs_suggestion_normal: (ant != 0).then_some(ant),
        adcs_suggestion_flipped: (ant != 0).then_some(3 - ant),
    })
}

pub fn comms_bulk_file_downlink_start(
    a: &CommsBulkDownlinkStartArgs<'_>,
) -> TcmdResult<Message<'static>> {
    comms::bulk_file_downlink_start(a.file_path, a.start_offset, a.max_bytes).map_err(
        |e| match e {
            Some(e) => tcmd_err!(10, "Downlink start failed (LFS error): {}", e),
            None => tcmd_err!(
                11,
                "Downlink start failed (non-LFS logical error): start offset past end of file"
            ),
        },
    )?;
    Ok(Message {
        message: "Bulk file downlink started successfully!",
    })
}

pub fn comms_bulk_file_downlink_pause() -> TcmdResult<Message<'static>> {
    comms::bulk_file_downlink_pause()
        .map_err(|()| tcmd_err!(1, "Bulk downlink pause failed: not downlinking"))?;
    Ok(Message {
        message: "Bulk file downlink paused.",
    })
}

pub fn comms_bulk_file_downlink_resume() -> TcmdResult<Message<'static>> {
    comms::bulk_file_downlink_resume()
        .map_err(|()| tcmd_err!(1, "Bulk downlink resume failed: not paused"))?;
    Ok(Message {
        message: "Bulk file downlink resumed.",
    })
}

pub fn comms_bulk_uplink_open_file(a: &CommsBulkUplinkOpenArgs<'_>) -> TcmdResult<OwnedMessage> {
    let truncate = if a.mode.eq_ignore_ascii_case("truncate") {
        true
    } else if a.mode.eq_ignore_ascii_case("append") {
        false
    } else {
        return Err(tcmd_err!(
            3,
            "Error: Invalid mode \"{}\". Must be \"truncate\" or \"append\".",
            a.mode
        ));
    };
    lfs_or_logic(
        comms::bulk_file_uplink_open_file(a.file_path, truncate),
        "Bulk uplink open",
    )?;
    Ok(OwnedMessage::new(format_args!(
        "Bulk uplink file opened successfully: \"{}\" ({}).",
        a.file_path,
        if truncate { "truncate" } else { "append" }
    )))
}

pub fn comms_bulk_uplink_close_file() -> TcmdResult<Message<'static>> {
    comms::bulk_file_uplink_close_file()
        .map_err(|()| tcmd_err!(2, "Bulk uplink close failed (logical error): no file open"))?;
    Ok(Message {
        message: "Bulk uplink file closed successfully.",
    })
}

#[derive(Serialize)]
pub struct BytesWritten {
    bytes_written: usize,
}

fn uplink_write(data: &[u8]) -> TcmdResult<BytesWritten> {
    lfs_or_logic(
        comms::bulk_file_uplink_write_bytes(data),
        "Bulk uplink write",
    )?;
    Ok(BytesWritten {
        bytes_written: data.len(),
    })
}

pub fn comms_bulk_uplink_write_bytes_hex(
    a: &CommsBulkUplinkHexArgs<'_>,
) -> TcmdResult<BytesWritten> {
    let mut buf = [0u8; 200];
    uplink_write(parse_hex(a.data_hex, &mut buf)?)
}

pub fn comms_bulk_uplink_write_bytes_base64(
    a: &CommsBulkUplinkBase64Args<'_>,
) -> TcmdResult<BytesWritten> {
    let mut buf = [0u8; 200];
    let n = waxsat_obc_telecommands::hex::decode_base64_into(a.data_base64, &mut buf)
        .map_err(|e| tcmd_err!(1, "Error parsing base64 bytes arg: {:?}", e))?;
    uplink_write(&buf[..n])
}

pub fn comms_bulk_uplink_seek(a: &CommsBulkUplinkSeekArgs) -> TcmdResult<OwnedMessage> {
    comms::bulk_file_uplink_seek(a.position)
        .map_err(|()| tcmd_err!(11, "Bulk uplink seek failed (logical error): no file open"))?;
    Ok(OwnedMessage::new(format_args!(
        "Bulk uplink seeked to byte offset {} successfully.",
        a.position
    )))
}
