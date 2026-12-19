//! Configuration variable telecommands. Port of `telecommands/config_telecommand_defs.c`.

use waxsat_obc_logic::config::{self, INT_VARS, STR_VARS};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_telecommands::args::config::{
    ConfigGetVarArgs, ConfigSetIntVarArgs, ConfigSetStrVarArgs,
};
use serde::Serialize;
use serde::ser::SerializeMap;

use super::{OwnedMessage, TcmdResult};
use crate::tcmd_err;

pub fn config_set_int_var(a: &ConfigSetIntVarArgs<'_>) -> TcmdResult<OwnedMessage> {
    config::set_int_variable(a.name, a.value)
        .map_err(|e| tcmd_err!(1, "Could not set config var: {} ({:?})", a.name, e))?;
    Ok(OwnedMessage::new(format_args!(
        "SUCCESS: Set config var: {} to: {}",
        a.name, a.value
    )))
}

pub fn config_set_str_var(a: &ConfigSetStrVarArgs<'_>) -> TcmdResult<OwnedMessage> {
    config::set_str_variable(a.name, a.value)
        .map_err(|e| tcmd_err!(1, "Could not set config var: {} ({:?})", a.name, e))?;
    Ok(OwnedMessage::new(format_args!(
        "SUCCESS: Set config var: {} to: {}",
        a.name, a.value
    )))
}

#[derive(Serialize)]
pub struct IntVarJson {
    pub name: &'static str,
    pub value: u32,
}

#[derive(Serialize)]
pub struct StrVarJson {
    pub name: &'static str,
    pub value: heapless::String<255>,
}

pub fn config_get_int_var_json(a: &ConfigGetVarArgs<'_>) -> TcmdResult<IntVarJson> {
    let (name, var) = config::find_int_var(a.name)
        .ok_or_else(|| tcmd_err!(1, "Could not find variable '{}'", a.name))?;
    Ok(IntVarJson {
        name,
        value: var.get(),
    })
}

pub fn config_get_str_var_json(a: &ConfigGetVarArgs<'_>) -> TcmdResult<StrVarJson> {
    let var = config::find_str_var(a.name)
        .ok_or_else(|| tcmd_err!(1, "Could not find variable '{}'", a.name))?;
    Ok(StrVarJson {
        name: var.name,
        value: (var.get)(),
    })
}

/// Logs each variable as a JSON line.
pub fn config_get_all_vars_jsonl() -> TcmdResult<OwnedMessage> {
    let mut buf = [0u8; 400];
    for &(name, var) in INT_VARS {
        let n = serde_json_core::to_slice(
            &IntVarJson {
                name,
                value: var.get(),
            },
            &mut buf,
        )
        .unwrap_or(0);
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Normal,
            LogSink::ALL,
            "{}",
            core::str::from_utf8(&buf[..n]).unwrap_or("")
        );
    }
    for var in STR_VARS {
        let n = serde_json_core::to_slice(
            &StrVarJson {
                name: var.name,
                value: (var.get)(),
            },
            &mut buf,
        )
        .unwrap_or(0);
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Normal,
            LogSink::ALL,
            "{}",
            core::str::from_utf8(&buf[..n]).unwrap_or("")
        );
    }
    Ok(OwnedMessage::new(format_args!(
        "SUCCESS: Showed all config variables ({} int, {} str)",
        INT_VARS.len(),
        STR_VARS.len()
    )))
}

/// `{"name": value, ...}` for all integer variables.
pub struct AllIntVars;

impl Serialize for AllIntVars {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(INT_VARS.len()))?;
        for &(name, var) in INT_VARS {
            m.serialize_entry(name, &var.get())?;
        }
        m.end()
    }
}

pub fn config_get_all_int_vars_json() -> TcmdResult<AllIntVars> {
    Ok(AllIntVars)
}
