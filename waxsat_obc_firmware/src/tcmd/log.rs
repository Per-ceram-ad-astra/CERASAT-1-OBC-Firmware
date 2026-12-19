//! Logging telecommands. Port of `telecommands/log_telecommand_defs.c`.

use waxsat_obc_logic::log::{
    self, LOG_MEMORY_NUMBER_OF_ENTRIES, LogSink, LogSystem, SinkConfig, SystemConfig,
};
use waxsat_obc_telecommands::args::log::*;
use serde::Serialize;
use serde::ser::SerializeSeq;

use super::{OwnedMessage, TCMD_MAX_RESPONSE_LEN, TcmdResult};
use crate::tcmd_err;

fn sink(name: &str) -> TcmdResult<LogSink> {
    log::sink_from_name(name).ok_or_else(|| tcmd_err!(1, "Unknown sink: {}", name))
}

fn system(name: &str) -> TcmdResult<LogSystem> {
    log::system_from_name(name).ok_or_else(|| tcmd_err!(1, "Unknown system: {}", name))
}

pub fn log_set_sink_enabled_state(a: &LogSinkStateArgs<'_>) -> TcmdResult<OwnedMessage> {
    log::set_sink_enabled_state(sink(a.sink)?, a.enabled);
    Ok(OwnedMessage::new(format_args!(
        "Sink {} enabled={}",
        a.sink, a.enabled
    )))
}

pub fn log_set_system_file_logging_enabled_state(
    a: &LogSystemStateArgs<'_>,
) -> TcmdResult<OwnedMessage> {
    log::set_system_file_logging_enabled_state(system(a.system)?, a.enabled);
    Ok(OwnedMessage::new(format_args!(
        "System {} file logging enabled={}",
        a.system, a.enabled
    )))
}

pub fn log_set_sink_debugging_messages_state(a: &LogSinkStateArgs<'_>) -> TcmdResult<OwnedMessage> {
    log::set_sink_debugging_messages_enabled_state(sink(a.sink)?, a.enabled);
    Ok(OwnedMessage::new(format_args!(
        "Sink {} debugging messages enabled={}",
        a.sink, a.enabled
    )))
}

pub fn log_set_system_debugging_messages_state(
    a: &LogSystemStateArgs<'_>,
) -> TcmdResult<OwnedMessage> {
    log::set_system_debugging_messages_enabled_state(system(a.system)?, a.enabled);
    Ok(OwnedMessage::new(format_args!(
        "System {} debugging messages enabled={}",
        a.system, a.enabled
    )))
}

pub fn log_set_system_severity_mask(a: &LogSystemSeverityMaskArgs<'_>) -> TcmdResult<OwnedMessage> {
    log::set_system_severity_mask(system(a.system)?, a.severity_mask);
    Ok(OwnedMessage::new(format_args!(
        "System {} severity mask set to {}",
        a.system, a.severity_mask
    )))
}

pub fn log_report_all_sink_enabled_states() -> TcmdResult<[SinkConfig; log::NUMBER_OF_SINKS]> {
    Ok(log::sink_configs())
}

pub fn log_report_all_system_file_logging_states()
-> TcmdResult<[SystemConfig; log::NUMBER_OF_SYSTEMS]> {
    Ok(log::system_configs())
}

/// Messages from the in-memory log table, fetched lazily while serializing, and stopping before
/// the response buffer would overflow.
pub struct MemoryMessages {
    /// Memory-table indices, in output order.
    indices: heapless::Vec<u8, LOG_MEMORY_NUMBER_OF_ENTRIES>,
}

impl Serialize for MemoryMessages {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let budget = TCMD_MAX_RESPONSE_LEN - 64;
        let mut used = 0;
        let mut seq = s.serialize_seq(None)?;
        for &i in &self.indices {
            let msg = log::memory_table_message_at(usize::from(i));
            // JSON escaping can grow a message; reserve for the worst common case (\n, quotes).
            used += msg.len() + 8;
            if used > budget {
                break;
            }
            seq.serialize_element(msg.as_str())?;
        }
        seq.end()
    }
}

#[allow(clippy::cast_possible_truncation)]
fn index_back_from_newest(back: usize) -> u8 {
    let newest = log::memory_table_index_of_most_recent_entry();
    ((newest + LOG_MEMORY_NUMBER_OF_ENTRIES - (back % LOG_MEMORY_NUMBER_OF_ENTRIES))
        % LOG_MEMORY_NUMBER_OF_ENTRIES) as u8
}

/// Newest first, starting `offset` back from the newest (C: `log_report_messages_from_memory`).
pub fn log_report_messages_from_memory(a: &LogReportMessagesArgs) -> TcmdResult<MemoryMessages> {
    let max = LOG_MEMORY_NUMBER_OF_ENTRIES;
    let offset = if a.offset as usize > max {
        0
    } else {
        a.offset as usize
    };
    let count = if a.count == 0 || a.count as usize > max {
        max
    } else {
        a.count as usize
    };
    let indices = (offset..max)
        .take(count)
        .map(index_back_from_newest)
        .collect();
    Ok(MemoryMessages { indices })
}

/// Oldest first, ending with the newest (C: `log_report_n_latest_messages_from_memory`).
pub fn log_report_n_latest_messages_from_memory(
    a: &LogReportNLatestArgs,
) -> TcmdResult<MemoryMessages> {
    let n = a.count as usize;
    if n > LOG_MEMORY_NUMBER_OF_ENTRIES {
        return Err(tcmd_err!(
            2,
            "Requested number of log messages must be at most {}",
            LOG_MEMORY_NUMBER_OF_ENTRIES
        ));
    }
    let indices = (0..n).rev().map(index_back_from_newest).collect();
    Ok(MemoryMessages { indices })
}
