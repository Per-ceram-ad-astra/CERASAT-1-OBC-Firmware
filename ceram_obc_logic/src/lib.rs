//! Hardware-independent logic for the CERAM-SAT-1 OBC firmware. Testable on the host.
#![cfg_attr(not(test), no_std)]
#![allow(non_upper_case_globals)] // Config variables keep their C names (used over the radio).

#[cfg(test)]
extern crate std;

pub mod config;
pub mod eps;
pub mod gnss;
pub mod heatshrink;
pub mod log;
pub mod search;
pub mod timekeeping;
#[allow(non_snake_case)] // C JSON field names like `x_nT`, `current_mA`.
pub mod adcs;
pub mod agenda;
pub mod antenna;
pub mod comms_packets;
pub mod kiss;
pub mod littlefs;
