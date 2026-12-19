//! Agenda telecommands. Port of `telecommands/agenda_telecommand_defs.c`.

use waxsat_obc_logic::agenda::Agenda;
use waxsat_obc_telecommands::TELECOMMAND_DEFINITIONS;
use waxsat_obc_telecommands::args::agenda::*;
use serde::Serialize;
use serde::ser::{SerializeMap, SerializeSeq};

use super::{OwnedMessage, Response, TcmdResult, respond};
use crate::executor::{self, with_agenda};
use crate::tcmd_err;

/// `{"tcmd_name": [{"tssent":..,"tsexec":..}, ...], ...}` for pending entries.
struct Grouped<'a>(&'a Agenda);

impl Serialize for Grouped<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Entry {
            tssent: u64,
            tsexec: u64,
        }
        struct List<'a>(&'a Agenda, u16);
        impl Serialize for List<'_> {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                let mut seq = s.serialize_seq(None)?;
                for (_, e) in self.0.pending().filter(|(_, e)| e.tcmd_idx == self.1) {
                    seq.serialize_element(&Entry {
                        tssent: e.timestamp_sent,
                        tsexec: e.timestamp_to_execute,
                    })?;
                }
                seq.end()
            }
        }
        let mut m = s.serialize_map(None)?;
        for (idx, def) in TELECOMMAND_DEFINITIONS.iter().enumerate() {
            #[allow(clippy::cast_possible_truncation)]
            let idx = idx as u16;
            if self.0.pending().any(|(_, e)| e.tcmd_idx == idx) {
                m.serialize_entry(def.name, &List(self.0, idx))?;
            }
        }
        m.end()
    }
}

/// Serialized while holding the agenda (no `.await` inside).
pub fn agenda_fetch_json_grouped(out: &mut Response) -> u8 {
    with_agenda(|a| {
        if a.used_slots_count() == 0 {
            out.clear();
            let _ = out.extend_from_slice(b"{}");
            return 1;
        }
        respond(out, Ok(Grouped(a)))
    })
}

pub fn agenda_fetch_logged_jsonl() -> TcmdResult<OwnedMessage> {
    let n = executor::log_pending_agenda_entries();
    if n == 0 {
        return Err(tcmd_err!(1, "No entries in the agenda."));
    }
    Ok(OwnedMessage::new(format_args!(
        "Logged {} pending agenda entries.",
        n
    )))
}

pub fn agenda_delete_all() -> TcmdResult<OwnedMessage> {
    let n = with_agenda(Agenda::delete_all);
    Ok(OwnedMessage::new(format_args!(
        "Deleted all {} entries from the agenda.",
        n
    )))
}

pub fn agenda_delete_by_tssent(a: &AgendaDeleteByTssentArgs) -> TcmdResult<OwnedMessage> {
    let mut name = "";
    let n = with_agenda(|ag| {
        ag.delete_where(|e| {
            let hit = e.timestamp_sent == a.tssent;
            if hit {
                name = TELECOMMAND_DEFINITIONS[usize::from(e.tcmd_idx)].name;
            }
            hit
        })
    });
    if n == 0 {
        return Err(tcmd_err!(
            1,
            "Telecommand with tssent={} not found in agenda.",
            a.tssent
        ));
    }
    Ok(OwnedMessage::new(format_args!(
        "Telecommand with tssent={} ({}) deleted from agenda. Deleted {} telecommand(s).",
        a.tssent, name, n
    )))
}

pub fn agenda_delete_by_name(a: &AgendaDeleteByNameArgs<'_>) -> TcmdResult<OwnedMessage> {
    let pending_at_start = with_agenda(|ag| ag.used_slots_count());
    if pending_at_start == 0 {
        return Err(tcmd_err!(
            1,
            "TCMD_agenda_delete_by_name: No pending telecommands in the agenda."
        ));
    }
    let idx = TELECOMMAND_DEFINITIONS
        .iter()
        .position(|d| d.name.eq_ignore_ascii_case(a.name))
        .ok_or_else(|| {
            tcmd_err!(
                2,
                "TCMD_agenda_delete_by_name: Invalid telecommand name passed in the function."
            )
        })?;
    let (n, remaining) = with_agenda(|ag| {
        (
            ag.delete_where(|e| usize::from(e.tcmd_idx) == idx),
            ag.used_slots_count(),
        )
    });
    Ok(OwnedMessage::new(format_args!(
        "TCMD_agenda_delete_by_name: Removed {}/{} telecommands with name='{}' from agenda. {} remain.",
        n, pending_at_start, a.name, remaining
    )))
}

pub fn agenda_enqueue_from_file(a: &AgendaEnqueueFromFileArgs<'_>) -> TcmdResult<OwnedMessage> {
    let before = with_agenda(|ag| ag.used_slots_count());
    let max = if a.max_tsexec_exclusive == 0 {
        u64::MAX
    } else {
        a.max_tsexec_exclusive
    };
    let r =
        executor::parse_tcmds_from_file_and_enqueue(a.file_path, a.min_tsexec_inclusive, max, 100);
    let after = with_agenda(|ag| ag.used_slots_count());
    if let Err(e) = r {
        return Err(tcmd_err!(
            e,
            "Error enqueuing telecommands from file: Error {}. Pending Commands: {} -> {} ({} added).",
            e,
            before,
            after,
            after.saturating_sub(before)
        ));
    }
    Ok(OwnedMessage::new(format_args!(
        "Successfully enqueued telecommands from file. Pending Commands: {} -> {} ({} added).",
        before,
        after,
        after.saturating_sub(before)
    )))
}
