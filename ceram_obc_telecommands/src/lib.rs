//! Telecommand definitions and parsing for the CERAM-SAT-1 OBC.
//!
//! A telecommand is one line:
//!
//! ```text
//! name({"arg":1,...})
//! name({"arg":1,...})@{"tssent":1716611908453,"tsexec":1716611999999,"resp_fname":"x.txt","sha256":"<hex>"}
//! ```
//!
//! - The arguments are a JSON object (or nothing, for commands without arguments), deserialized
//!   into the command's argument struct with `serde`.
//! - The optional `@{...}` envelope carries the CTS-SAT-1 suffix tags (all fields optional):
//!   - `tssent`: unique id / send time (ms). Duplicates are rejected when
//!     `TCMD_require_unique_tssent` is set.
//!   - `tsexec`: unix time (ms) at which to execute; absent or 0 means immediately.
//!   - `resp_fname`: file to append the response to.
//!   - `sha256`: hex SHA-256 of the line up to and including the closing `)`.
#![cfg_attr(not(test), no_std)]

#[cfg(test)]
extern crate std;

use serde::{Deserialize, Serialize};

pub mod args;
mod definitions;
pub mod hex;

pub use definitions::{TELECOMMAND_DEFINITIONS, Telecommand};

/// Max length of the stored JSON arguments (C: `TCMD_ARGS_STR_NO_PARENS_SIZE`, was 240).
pub const TCMD_ARGS_MAX_LEN: usize = 300;
/// Max length of a full telecommand line.
pub const TCMD_MAX_FULL_LENGTH: usize = 512;
/// Max length of `resp_fname` (C: `TCMD_MAX_RESP_FNAME_LEN` - 1).
pub const TCMD_MAX_RESP_FNAME_LEN: usize = 63;

/// The permission/risk level of a telecommand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(u8)]
pub enum ReadinessLevel {
    /// Intended for normal operation in flight.
    ForOperation = 0,
    /// Generally safe in flight, but require expert knowledge.
    ForRecoveryOrExpert = 10,
    /// E.g. "test the flash memory": corrupts the filesystem but is flight-safe.
    FlightTesting = 20,
    /// Especially for commands which only work over the umbilical UART.
    GroundUsageOnly = 30,
    /// High risk and unsafe.
    HighRiskAndUnsafe = 40,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct TelecommandDefinition {
    pub name: &'static str,
    pub readiness_level: ReadinessLevel,
}

/// Argument struct for commands which take no arguments.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ParseError {
    EmptyCommand,
    UnknownTelecommand,
    MissingOpenParen,
    MissingCloseParen,
    InvalidArgsJson,
    ArgsTooLong,
    InvalidEnvelope,
    TrailingCharacters,
    RespFnameTooLong,
    Sha256Required,
    Sha256Invalid,
    Sha256Mismatch,
}

/// The suffix-tag envelope.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    tssent: Option<u64>,
    tsexec: Option<u64>,
    #[serde(borrow)]
    resp_fname: Option<&'a str>,
    sha256: Option<&'a str>,
}

/// A telecommand line split into its parts, with its arguments validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTelecommand<'a> {
    /// Index into [`TELECOMMAND_DEFINITIONS`].
    pub tcmd_idx: usize,
    /// The JSON arguments (may be empty).
    pub args_json: &'a str,
    pub timestamp_sent: u64,
    pub timestamp_to_execute: u64,
    /// Empty when absent.
    pub resp_fname: &'a str,
}

/// Find a telecommand by name.
#[must_use]
pub fn telecommand_index(name: &str) -> Option<usize> {
    TELECOMMAND_DEFINITIONS.iter().position(|d| d.name == name)
}

/// Returns the length of the JSON value starting at `s[0]` (an object or array), or `None`.
/// String-aware, so brackets inside strings are ignored.
fn json_value_len(s: &[u8]) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, &c) in s.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                in_string = false;
            }
            continue;
        }
        match c {
            b'"' => in_string = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// Deserialize a JSON args string into `T`. Empty input is treated as `{}`.
///
/// # Errors
/// `InvalidArgsJson` if the JSON doesn't match `T` or has trailing characters.
pub fn parse_json<'a, T: Deserialize<'a>>(args_json: &'a str) -> Result<T, ParseError> {
    let trimmed = args_json.trim();
    let input = if trimmed.is_empty() { "{}" } else { trimmed };
    let (value, used) = serde_json_core::from_str::<T>(input).map_err(|_| ParseError::InvalidArgsJson)?;
    if !input[used..].trim().is_empty() {
        return Err(ParseError::InvalidArgsJson);
    }
    Ok(value)
}

/// Parse and validate a full telecommand line.
///
/// `sha256_fn` computes SHA-256 (injected so this crate stays dependency-light);
/// `require_sha256` mirrors the `TCMD_require_valid_sha256` config variable.
///
/// # Errors
/// See [`ParseError`].
pub fn parse_telecommand_line<'a>(
    line: &'a str,
    require_sha256: bool,
    sha256_fn: fn(&[u8]) -> [u8; 32],
) -> Result<ParsedTelecommand<'a>, ParseError> {
    let line = line.trim();
    if line.is_empty() {
        return Err(ParseError::EmptyCommand);
    }
    let open = line.find('(').ok_or(ParseError::MissingOpenParen)?;
    let name = line[..open].trim();
    let tcmd_idx = telecommand_index(name).ok_or(ParseError::UnknownTelecommand)?;

    // Args: either nothing, or one JSON object, then ')'.
    let rest = line[open + 1..].trim_start();
    if rest.is_empty() {
        return Err(ParseError::MissingCloseParen);
    }
    let args_len = if rest.starts_with(')') { 0 } else { json_value_len(rest.as_bytes()).ok_or(ParseError::InvalidArgsJson)? };
    let args_json = &rest[..args_len];
    let after_args = rest[args_len..].trim_start();
    if !after_args.starts_with(')') {
        return Err(ParseError::MissingCloseParen);
    }
    let close_idx = line.len() - after_args.len(); // Index of ')' in `line`.
    if args_json.len() > TCMD_ARGS_MAX_LEN {
        return Err(ParseError::ArgsTooLong);
    }

    // Optional envelope.
    let tail = after_args[1..].trim();
    let envelope: Envelope<'a> = if tail.is_empty() {
        Envelope::default()
    } else {
        let env_str = tail.strip_prefix('@').ok_or(ParseError::TrailingCharacters)?.trim_start();
        let len = json_value_len(env_str.as_bytes()).ok_or(ParseError::InvalidEnvelope)?;
        if !env_str[len..].trim().is_empty() {
            return Err(ParseError::TrailingCharacters);
        }
        serde_json_core::from_str::<Envelope<'a>>(&env_str[..len])
            .map_err(|_| ParseError::InvalidEnvelope)?
            .0
    };

    match envelope.sha256 {
        None if require_sha256 => return Err(ParseError::Sha256Required),
        None => {}
        Some(hex_str) => {
            let mut expected = [0u8; 32];
            if hex::decode_into(hex_str, &mut expected) != Ok(32) {
                return Err(ParseError::Sha256Invalid);
            }
            if sha256_fn(&line.as_bytes()[..=close_idx]) != expected {
                return Err(ParseError::Sha256Mismatch);
            }
        }
    }

    let resp_fname = envelope.resp_fname.unwrap_or("");
    if resp_fname.len() > TCMD_MAX_RESP_FNAME_LEN {
        return Err(ParseError::RespFnameTooLong);
    }

    // Validate the args now, so errors are reported on reception (not at execution time).
    Telecommand::parse_args(tcmd_idx, args_json)?;

    Ok(ParsedTelecommand {
        tcmd_idx,
        args_json,
        timestamp_sent: envelope.tssent.unwrap_or(0),
        timestamp_to_execute: envelope.tsexec.unwrap_or(0),
        resp_fname,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_sha(_: &[u8]) -> [u8; 32] {
        [0; 32]
    }

    #[test]
    fn test_parse_no_args() {
        for line in ["hello_world()", " hello_world() ", "hello_world({})", "hello_world( )\r\n"] {
            let p = parse_telecommand_line(line, false, no_sha).unwrap();
            assert_eq!(TELECOMMAND_DEFINITIONS[p.tcmd_idx].name, "hello_world");
            assert_eq!(p.timestamp_to_execute, 0);
        }
        assert!(matches!(Telecommand::parse_args(telecommand_index("hello_world").unwrap(), ""), Ok(Telecommand::hello_world(_))));
    }

    #[test]
    fn test_parse_invalid() {
        assert_eq!(parse_telecommand_line("", false, no_sha), Err(ParseError::EmptyCommand));
        assert_eq!(parse_telecommand_line("PINGS", false, no_sha), Err(ParseError::MissingOpenParen));
        assert_eq!(parse_telecommand_line("nope()", false, no_sha), Err(ParseError::UnknownTelecommand));
        assert_eq!(parse_telecommand_line("hello_world(", false, no_sha), Err(ParseError::MissingCloseParen));
        assert_eq!(parse_telecommand_line("hello_world(){}", false, no_sha), Err(ParseError::TrailingCharacters));
        assert_eq!(parse_telecommand_line(r#"hello_world({"x":1})"#, false, no_sha), Err(ParseError::InvalidArgsJson));
        assert_eq!(parse_telecommand_line(r#"echo_back_uint32_args({"arg0":1})"#, false, no_sha), Err(ParseError::InvalidArgsJson));
        assert_eq!(parse_telecommand_line(r#"hello_world()@{"bogus":1}"#, false, no_sha), Err(ParseError::InvalidEnvelope));
        assert_eq!(parse_telecommand_line("hello_world()", true, no_sha), Err(ParseError::Sha256Required));
    }

    #[test]
    fn test_parse_args_and_envelope() {
        let line = r#"echo_back_args({"text":"a ) b @{"})@{"tssent":1716611908453,"tsexec":1716611999999,"resp_fname":"dir/x.txt"}"#;
        let p = parse_telecommand_line(line, false, no_sha).unwrap();
        assert_eq!(p.args_json, r#"{"text":"a ) b @{"}"#);
        assert_eq!(p.timestamp_sent, 1_716_611_908_453);
        assert_eq!(p.timestamp_to_execute, 1_716_611_999_999);
        assert_eq!(p.resp_fname, "dir/x.txt");
        match Telecommand::parse_args(p.tcmd_idx, p.args_json).unwrap() {
            Telecommand::echo_back_args(a) => assert_eq!(a.text, "a ) b @{"),
            _ => panic!(),
        }
    }

    #[test]
    fn test_sha256_check() {
        fn fake_sha(data: &[u8]) -> [u8; 32] {
            let mut out = [0u8; 32];
            out[0] = u8::try_from(data.len()).unwrap();
            out
        }
        // "hello_world()" has 13 bytes -> first byte 0x0d.
        let good = "hello_world()@{\"sha256\":\"0d00000000000000000000000000000000000000000000000000000000000000\"}";
        assert!(parse_telecommand_line(good, true, fake_sha).is_ok());
        let bad = good.replace("0d00", "0e00");
        assert_eq!(parse_telecommand_line(&bad, true, fake_sha), Err(ParseError::Sha256Mismatch));
    }

    #[test]
    fn test_names_unique() {
        for (i, a) in TELECOMMAND_DEFINITIONS.iter().enumerate() {
            for b in &TELECOMMAND_DEFINITIONS[i + 1..] {
                assert_ne!(a.name, b.name);
            }
        }
    }
}
