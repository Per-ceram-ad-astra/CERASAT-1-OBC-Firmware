//! Telecommand agenda and execution. Port of `telecommand_exec/telecommand_executor.c`.

use waxsat_obc_logic::agenda::{
    Agenda, AgendaAddError, AgendaEntry, AgendaEntryState, TCMD_AGENDA_SIZE,
};
use waxsat_obc_logic::config;
use waxsat_obc_logic::log::{self, LogContext, LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::timekeeping;
use waxsat_obc_telecommands::{ParseError, ParsedTelecommand, TELECOMMAND_DEFINITIONS, Telecommand};
use serde::Serialize;

use crate::shared::Shared;
use crate::tcmd::{self, Response};
use crate::{comms, fs, uart};

pub static AGENDA: Shared<Agenda> = Shared::new(Agenda::new());

/// Run `f` with the agenda. Panics on re-entrancy, which cannot happen: no caller holds it
/// across another agenda call.
pub fn with_agenda<R>(f: impl FnOnce(&mut Agenda) -> R) -> R {
    AGENDA.try_with(f).expect("agenda re-entrancy")
}

/// C: `TCMD_add_tcmd_to_agenda()`.
///
/// # Errors
/// See [`AgendaAddError`]; logged here.
pub fn add_to_agenda(parsed: &ParsedTelecommand<'_>) -> Result<usize, AgendaAddError> {
    let require_unique = config::TCMD_require_unique_tssent.get() != 0;
    let r = with_agenda(|a| a.add(parsed, require_unique));
    match r {
        Ok((slot, was_full)) => {
            if was_full {
                log_message!(
                    LogSystem::Telecommand,
                    LogSeverity::Critical,
                    LogSink::ALL,
                    "Agenda is full! Overwriting slot {}. Ensure you are not sending telecommands too quickly.",
                    slot
                );
            }
            Ok(slot)
        }
        Err(e) => {
            log_message!(
                LogSystem::Telecommand,
                LogSeverity::Error,
                LogSink::ALL,
                "Telecommand not added to agenda: {:?}",
                e
            );
            Err(e)
        }
    }
}

/// Log the parse error of a received telecommand line (C: `TCMD_parse_full_telecommand` errors).
pub fn log_parse_error(e: ParseError) {
    log_message!(
        LogSystem::Telecommand,
        LogSeverity::Error,
        LogSink::ALL,
        "Error parsing telecommand: {:?}",
        e
    );
}

/// Parse a received line and add it to the agenda.
pub fn parse_and_enqueue(line: &str) {
    let require_sha = config::TCMD_require_valid_sha256.get() != 0;
    match waxsat_obc_telecommands::parse_telecommand_line(line, require_sha, crate::crypto::sha256) {
        Ok(parsed) => {
            let _ = add_to_agenda(&parsed);
        }
        Err(e) => log_parse_error(e),
    }
}

/// C: `TCMD_store_resp_to_file()`.
fn store_resp_to_file(e: &AgendaEntry, response: &[u8], duration_ms: u32, code: u8) {
    #[derive(Serialize)]
    struct Header<'a> {
        ts_sent: u64,
        ts_done: u64,
        tcmd: &'a str,
        duration_ms: u32,
        #[serde(rename = "return")]
        ret: u8,
        args: &'a str,
    }
    let header = Header {
        ts_sent: e.timestamp_sent,
        ts_done: timekeeping::get_current_unix_epoch_time_ms(),
        tcmd: TELECOMMAND_DEFINITIONS[usize::from(e.tcmd_idx)].name,
        duration_ms,
        ret: code,
        args: &e.args_json,
    };
    let mut buf = [0u8; 200 + waxsat_obc_telecommands::TCMD_ARGS_MAX_LEN * 2];
    let n = serde_json_core::to_slice(&header, &mut buf).unwrap_or(0);
    let r = fs::with(|lfs| {
        lfs.ensure_mounted()?;
        lfs.with_file(
            &e.resp_fname,
            waxsat_obc_logic::littlefs::OpenFlags::WRITE
                | waxsat_obc_logic::littlefs::OpenFlags::CREATE
                | waxsat_obc_logic::littlefs::OpenFlags::APPEND,
            |f| {
                f.write(&buf[..n])?;
                f.write(b"\n")?;
                f.write(response)?;
                f.write(b"\n[END_RESPONSE]\n")
            },
        )
    });
    if let Err(err) = r {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Error,
            LogSink::ALL,
            "Error: TCMD_store_resp_to_file: failed to write '{}': {}",
            e.resp_fname.as_str(),
            err
        );
    }
}

/// Execute a telecommand (not from the agenda), returning the response code.
/// C: `TCMD_execute_parsed_telecommand_now()`.
async fn execute_now(e: &AgendaEntry, out: &mut Response) -> u8 {
    out.clear();
    let Some(def) = TELECOMMAND_DEFINITIONS.get(usize::from(e.tcmd_idx)) else {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Error,
            LogSink::ALL,
            "Error: TCMD_execute_parsed_telecommand: tcmd_idx out of bounds ({}).",
            e.tcmd_idx
        );
        return 254;
    };
    log_message!(
        LogSystem::Telecommand,
        LogSeverity::Normal,
        LogSink::ALL,
        "🚀 Executing telecommand '{}'.",
        def.name
    );

    let start = timekeeping::uptime_ms();
    let code = match Telecommand::parse_args(usize::from(e.tcmd_idx), &e.args_json) {
        Ok(t) => tcmd::dispatch(t, out).await,
        // Validated at receive time, so only reachable if the agenda was corrupted.
        Err(err) => tcmd::respond::<()>(out, Err(crate::tcmd_err!(252, "Invalid args: {:?}", err))),
    };
    let duration_ms = timekeeping::uptime_ms().wrapping_sub(start);

    log_message!(
        LogSystem::Telecommand,
        if code == 0 {
            LogSeverity::Normal
        } else {
            LogSeverity::Error
        },
        LogSink::ALL,
        "{} Telecommand '{}' executed. Duration={}ms, err={}",
        if code == 0 { "🟢" } else { "🔴" },
        def.name,
        duration_ms,
        code
    );

    let _ = comms::downlink_tcmd_response(
        e.timestamp_sent,
        code,
        u16::try_from(duration_ms).unwrap_or(u16::MAX),
        out,
    );

    uart::debug_print("==========================\n");
    let _ = uart::write(uart::Port::Debug, out);
    uart::debug_print("\n==========================\n");

    if !e.resp_fname.is_empty() {
        store_resp_to_file(e, out, duration_ms, code);
    }
    code
}

/// C: `TCMD_execute_telecommand_in_agenda()`.
pub async fn execute_in_agenda(slot: usize, out: &mut Response) -> u8 {
    // Copy out the entry: the telecommand may modify the agenda while running.
    let entry = with_agenda(|a| {
        let e = a.entry(slot);
        if e.state == AgendaEntryState::Invalid {
            return None;
        }
        let e = e.clone();
        a.set_state(slot, AgendaEntryState::Executing);
        Some(e)
    });
    let Some(entry) = entry else {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Error,
            LogSink::ALL,
            "Error: TCMD_execute_telecommand_in_agenda: slot {} is invalidated",
            slot
        );
        return 253;
    };

    log_message!(
        LogSystem::Telecommand,
        LogSeverity::Debug,
        LogSink::ALL,
        "Executing telecommand from agenda slot {}, sent at tssent={}, scheduled for tsexec={}, logging to file: '{}'.",
        slot,
        entry.timestamp_sent,
        entry.timestamp_to_execute,
        if entry.resp_fname.is_empty() {
            "None"
        } else {
            &entry.resp_fname
        }
    );

    log::set_current_log_context(if entry.timestamp_to_execute > 0 {
        LogContext::ScheduledTelecommand
    } else {
        LogContext::ImmediateTelecommand
    });

    let code = execute_now(&entry, out).await;

    // Invalidate after execution, in case the telecommand enqueued others.
    with_agenda(|a| a.set_state(slot, AgendaEntryState::Invalid));
    log::set_current_log_context(LogContext::Autonomous);
    code
}

/// C: `TCMD_log_pending_agenda_entries()`. Returns the number of pending entries.
pub fn log_pending_agenda_entries() -> usize {
    let count = with_agenda(|a| a.used_slots_count());
    if count == 0 {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Normal,
            LogSink::ALL,
            "TCMD_log_pending_agenda_entries: No entries in the agenda."
        );
        return 0;
    }
    log_message!(
        LogSystem::Telecommand,
        LogSeverity::Normal,
        LogSink::ALL,
        "TCMD_log_pending_agenda_entries: Pending agenda entries: {}",
        count
    );
    // Log outside the agenda borrow, one slot at a time.
    for slot in 0..TCMD_AGENDA_SIZE {
        let info = with_agenda(|a| {
            let e = a.entry(slot);
            (e.state == AgendaEntryState::ValidAndPending).then_some((
                e.timestamp_sent,
                e.timestamp_to_execute,
                e.tcmd_idx,
            ))
        });
        if let Some((tssent, tsexec, idx)) = info {
            log_message!(
                LogSystem::Telecommand,
                LogSeverity::Normal,
                LogSink::ALL,
                "{{\"slot_num\":\"{}\",\"timestamp_sent\":{},\"timestamp_to_execute\":{},\"tcmd_name\":\"{}\"}}",
                slot,
                tssent,
                tsexec,
                TELECOMMAND_DEFINITIONS[usize::from(idx)].name
            );
        }
    }
    count
}

/// Agenda file name that disables enqueueing from a file.
pub const AGENDA_FILENAME_DISABLED_SENTINEL: &str = "DISABLED";

/// C: `TCMD_parse_tcmds_from_file_and_enqueue()`. Lines are newline-terminated telecommands
/// (with their `@{...}` envelope). Only those with `min <= tsexec < max` are enqueued.
///
/// # Errors
/// C error codes: 5 = open failed, 6 = read failed, 8 = line too long.
pub fn parse_tcmds_from_file_and_enqueue(
    path: &str,
    min_tsexec_inclusive: u64,
    max_tsexec_exclusive: u64,
    max_enqueue_count: u32,
) -> Result<(), u8> {
    use waxsat_obc_logic::littlefs::OpenFlags;
    use waxsat_obc_telecommands::TCMD_MAX_FULL_LENGTH;

    if path == AGENDA_FILENAME_DISABLED_SENTINEL {
        return Ok(());
    }
    let require_sha = config::TCMD_require_valid_sha256.get() != 0;
    let (mut enqueued, mut filtered, mut failed) = (0u32, 0u32, 0u32);

    let r = fs::with(|lfs| {
        lfs.with_file(path, OpenFlags::READ, |f| {
            let mut line: heapless::Vec<u8, TCMD_MAX_FULL_LENGTH> = heapless::Vec::new();
            let mut too_long = false;
            let mut chunk = [0u8; 256];
            'outer: loop {
                let n = f.read(&mut chunk)?;
                // A final line without a newline is still parsed.
                let eof = n == 0;
                let bytes: &[u8] = if eof { b"\n" } else { &chunk[..n] };
                for &b in bytes {
                    if b != b'\n' {
                        if line.push(b).is_err() {
                            too_long = true;
                        }
                        continue;
                    }
                    if too_long {
                        return Ok(Err(8u8));
                    }
                    let text = core::str::from_utf8(&line).unwrap_or("").trim();
                    if !text.is_empty() {
                        match waxsat_obc_telecommands::parse_telecommand_line(text, require_sha, crate::crypto::sha256) {
                            Ok(p) if (min_tsexec_inclusive..max_tsexec_exclusive).contains(&p.timestamp_to_execute) => {
                                let _ = add_to_agenda(&p);
                                enqueued += 1;
                            }
                            Ok(_) => filtered += 1,
                            Err(e) => {
                                log_message!(
                                    LogSystem::Telecommand,
                                    LogSeverity::Error,
                                    LogSink::ALL,
                                    "Agenda File: Failed to parse TCMD: {} (err={:?})",
                                    text,
                                    e
                                );
                                failed += 1;
                            }
                        }
                    }
                    line.clear();
                    if enqueued >= max_enqueue_count {
                        log_message!(
                            LogSystem::Telecommand,
                            LogSeverity::Warning,
                            LogSink::ALL,
                            "Agenda File: Reached max enqueue count ({}). Shouldn't normally happen.",
                            enqueued
                        );
                        break 'outer;
                    }
                }
                if eof {
                    break;
                }
            }
            Ok(Ok(()))
        })
    });
    match r {
        Err(e) => {
            let severity = if path == config::DEFAULT_ACTIVE_AGENDA_FILENAME {
                LogSeverity::Debug
            } else {
                LogSeverity::Error
            };
            log_message!(
                LogSystem::Telecommand,
                severity,
                LogSink::ALL,
                "LFS error attempting to read agenda file: {}",
                e
            );
            return Err(5);
        }
        Ok(Err(code)) => {
            log_message!(
                LogSystem::Telecommand,
                LogSeverity::Error,
                LogSink::ALL,
                "TCMD too long in agenda file."
            );
            return Err(code);
        }
        Ok(Ok(())) => {}
    }
    let total = enqueued + filtered + failed;
    if failed > 0 {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Warning,
            LogSink::ALL,
            "Agenda File: Failed to parse {}/{} telecommands from agenda file.",
            failed,
            total
        );
    }
    log_message!(
        LogSystem::Telecommand,
        LogSeverity::Normal,
        LogSink::ALL,
        "Agenda File: Parsed {} telecommands and enqueued {}. Failed to parse {}/{} telecommands.",
        enqueued + filtered,
        enqueued,
        failed,
        total
    );
    Ok(())
}
