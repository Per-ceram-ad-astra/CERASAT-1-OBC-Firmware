//! The telecommand agenda (schedule/queue) and replay protection.
//!
//! Port of the data-structure part of `telecommand_exec/telecommand_executor.c`.

use waxsat_obc_telecommands::{ParsedTelecommand, TCMD_ARGS_MAX_LEN, TCMD_MAX_RESP_FNAME_LEN};
use heapless::String;
use serde::Serialize;

/// Max number of telecommands that can be stored in the agenda. Memory-constrained.
pub const TCMD_AGENDA_SIZE: usize = 750;
/// Max number of tssent values remembered for uniqueness validation.
pub const TCMD_TIMESTAMP_RECORD_SIZE: usize = 750;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum AgendaEntryState {
    Invalid,
    ValidAndPending,
    Executing,
}

#[derive(Clone, Debug)]
pub struct AgendaEntry {
    pub state: AgendaEntryState,
    pub tcmd_idx: u16,
    pub args_json: String<TCMD_ARGS_MAX_LEN>,
    pub timestamp_sent: u64,
    pub timestamp_to_execute: u64,
    pub resp_fname: String<TCMD_MAX_RESP_FNAME_LEN>,
}

impl AgendaEntry {
    const EMPTY: Self = Self {
        state: AgendaEntryState::Invalid,
        tcmd_idx: 0,
        args_json: String::new(),
        timestamp_sent: 0,
        timestamp_to_execute: 0,
        resp_fname: String::new(),
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AgendaAddError {
    /// C error code 20.
    RepeatedTssent,
    ArgsTooLong,
}

pub struct Agenda {
    entries: [AgendaEntry; TCMD_AGENDA_SIZE],
    last_used_slot: usize,
    tssent_store: [u64; TCMD_TIMESTAMP_RECORD_SIZE],
    tssent_head: usize,
    tssent_used_slots: usize,
    pub total_tcmd_queued_count: u32,
    pub latest_received_tcmd_timestamp_sent: u64,
}

impl Default for Agenda {
    fn default() -> Self {
        Self::new()
    }
}

impl Agenda {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: [AgendaEntry::EMPTY; TCMD_AGENDA_SIZE],
            last_used_slot: 0,
            tssent_store: [0; TCMD_TIMESTAMP_RECORD_SIZE],
            tssent_head: 0,
            tssent_used_slots: 0,
            total_tcmd_queued_count: 0,
            latest_received_tcmd_timestamp_sent: 0,
        }
    }

    /// Index of the first free slot after `last_used_slot`. If full, overwrite slot 0 (or slot 1
    /// if slot 0 is executing). Returns `(slot, was_full)`.
    fn free_slot_idx(&self) -> (usize, bool) {
        let mut slot = self.last_used_slot;
        for _ in 0..TCMD_AGENDA_SIZE {
            if self.entries[slot].state == AgendaEntryState::Invalid {
                return (slot, false);
            }
            slot = (slot + 1) % TCMD_AGENDA_SIZE;
        }
        if self.entries[0].state == AgendaEntryState::Executing { (1, true) } else { (0, true) }
    }

    /// Add a telecommand. When `require_unique_tssent`, duplicates (including tssent=0) are
    /// rejected. Returns `(slot, agenda_was_full)`.
    ///
    /// # Errors
    /// See [`AgendaAddError`].
    pub fn add(
        &mut self,
        parsed: &ParsedTelecommand<'_>,
        require_unique_tssent: bool,
    ) -> Result<(usize, bool), AgendaAddError> {
        if require_unique_tssent
            && (parsed.timestamp_sent == 0 || self.tssent_store[..self.tssent_used_slots].contains(&parsed.timestamp_sent))
        {
            return Err(AgendaAddError::RepeatedTssent);
        }
        let args_json = String::try_from(parsed.args_json).map_err(|_| AgendaAddError::ArgsTooLong)?;
        let resp_fname = String::try_from(parsed.resp_fname).map_err(|_| AgendaAddError::ArgsTooLong)?;

        if parsed.timestamp_sent > 0 {
            self.tssent_store[self.tssent_head] = parsed.timestamp_sent;
            self.tssent_head = (self.tssent_head + 1) % TCMD_TIMESTAMP_RECORD_SIZE;
            if self.tssent_used_slots < TCMD_TIMESTAMP_RECORD_SIZE {
                self.tssent_used_slots += 1;
            }
        }

        let (slot, was_full) = self.free_slot_idx();
        #[allow(clippy::cast_possible_truncation)]
        let tcmd_idx = parsed.tcmd_idx as u16;
        self.entries[slot] = AgendaEntry {
            state: AgendaEntryState::ValidAndPending,
            tcmd_idx,
            args_json,
            timestamp_sent: parsed.timestamp_sent,
            timestamp_to_execute: parsed.timestamp_to_execute,
            resp_fname,
        };
        self.total_tcmd_queued_count = self.total_tcmd_queued_count.wrapping_add(1);
        self.latest_received_tcmd_timestamp_sent = parsed.timestamp_sent;
        self.last_used_slot = slot;
        Ok((slot, was_full))
    }

    /// Number of pending entries.
    #[must_use]
    pub fn used_slots_count(&self) -> usize {
        self.entries.iter().filter(|e| e.state == AgendaEntryState::ValidAndPending).count()
    }

    /// The slot of the next telecommand to execute: the first with tsexec=0, otherwise the one
    /// with the lowest tsexec that is due. Ties go to the lowest slot number.
    ///
    /// Note: like the C version, EXECUTING slots are also considered (only one runs at a time).
    #[must_use]
    pub fn next_slot_to_execute(&self, current_time_ms: u64) -> Option<usize> {
        let mut earliest: Option<(usize, u64)> = None;
        for (slot, e) in self.entries.iter().enumerate() {
            if e.state == AgendaEntryState::Invalid {
                continue;
            }
            if e.timestamp_to_execute == 0 {
                return Some(slot);
            }
            if e.timestamp_to_execute <= current_time_ms && earliest.is_none_or(|(_, ts)| e.timestamp_to_execute < ts) {
                earliest = Some((slot, e.timestamp_to_execute));
            }
        }
        earliest.map(|(slot, _)| slot)
    }

    #[must_use]
    pub fn entry(&self, slot: usize) -> &AgendaEntry {
        &self.entries[slot]
    }

    pub fn set_state(&mut self, slot: usize, state: AgendaEntryState) {
        self.entries[slot].state = state;
    }

    /// Iterate over pending entries as `(slot, entry)`.
    pub fn pending(&self) -> impl Iterator<Item = (usize, &AgendaEntry)> {
        self.entries.iter().enumerate().filter(|(_, e)| e.state == AgendaEntryState::ValidAndPending)
    }

    /// Delete all pending entries. Returns the number deleted.
    pub fn delete_all(&mut self) -> usize {
        self.last_used_slot = 0;
        self.delete_where(|_| true)
    }

    /// Delete pending entries matching `pred`. Returns the number deleted.
    pub fn delete_where(&mut self, mut pred: impl FnMut(&AgendaEntry) -> bool) -> usize {
        let mut n = 0;
        for e in &mut self.entries {
            if e.state == AgendaEntryState::ValidAndPending && pred(e) {
                e.state = AgendaEntryState::Invalid;
                n += 1;
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::boxed::Box;

    fn p(tssent: u64, tsexec: u64) -> ParsedTelecommand<'static> {
        ParsedTelecommand { tcmd_idx: 0, args_json: "", timestamp_sent: tssent, timestamp_to_execute: tsexec, resp_fname: "" }
    }

    #[test]
    fn test_add_and_order() {
        let mut a = Box::new(Agenda::new());
        assert_eq!(a.next_slot_to_execute(1000), None);
        a.add(&p(1, 500), false).unwrap();
        a.add(&p(2, 300), false).unwrap();
        a.add(&p(3, 5000), false).unwrap();
        assert_eq!(a.used_slots_count(), 3);
        // Earliest due first.
        assert_eq!(a.next_slot_to_execute(1000), Some(1));
        a.set_state(1, AgendaEntryState::Invalid);
        assert_eq!(a.next_slot_to_execute(1000), Some(0));
        a.set_state(0, AgendaEntryState::Invalid);
        assert_eq!(a.next_slot_to_execute(1000), None);
        // tsexec=0 runs immediately.
        let (slot, _) = a.add(&p(4, 0), false).unwrap();
        assert_eq!(a.next_slot_to_execute(0), Some(slot));
    }

    #[test]
    fn test_unique_tssent() {
        let mut a = Box::new(Agenda::new());
        a.add(&p(10, 0), true).unwrap();
        assert_eq!(a.add(&p(10, 0), true), Err(AgendaAddError::RepeatedTssent));
        assert_eq!(a.add(&p(0, 0), true), Err(AgendaAddError::RepeatedTssent));
        assert!(a.add(&p(10, 0), false).is_ok());
    }

    #[test]
    fn test_full_agenda_overwrites_slot_0() {
        let mut a = Box::new(Agenda::new());
        for i in 0..TCMD_AGENDA_SIZE {
            assert_eq!(a.add(&p(0, 1), false).unwrap(), (i, false));
        }
        assert_eq!(a.add(&p(0, 1), false).unwrap(), (0, true));
        a.set_state(0, AgendaEntryState::Executing);
        assert_eq!(a.add(&p(0, 1), false).unwrap(), (1, true));
    }

    #[test]
    fn test_delete() {
        let mut a = Box::new(Agenda::new());
        a.add(&p(1, 0), false).unwrap();
        a.add(&p(2, 0), false).unwrap();
        assert_eq!(a.delete_where(|e| e.timestamp_sent == 2), 1);
        assert_eq!(a.used_slots_count(), 1);
        assert_eq!(a.delete_all(), 1);
        assert_eq!(a.used_slots_count(), 0);
    }
}
