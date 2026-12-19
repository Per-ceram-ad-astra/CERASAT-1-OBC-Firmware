//! Small pieces of global system state shared between modules (C: assorted globals).

use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use serde::Serialize;

/// The bootup/operation state (C: `CTS1_operation_state_enum_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(u8)]
pub enum OperationState {
    /// Booted, awaiting the antenna deployment countdown.
    BootedAndWaiting = 0,
    /// Deploying the antennas.
    Deploying = 1,
    /// Normal operation with radio transmission enabled.
    NominalWithRadioTx = 2,
    /// Normal operation with radio transmission disabled (bench testing).
    NominalWithoutRadioTx = 3,
}

impl OperationState {
    pub const fn name(self) -> &'static str {
        match self {
            Self::BootedAndWaiting => "BOOTED_AND_WAITING",
            Self::Deploying => "DEPLOYING",
            Self::NominalWithRadioTx => "NOMINAL_WITH_RADIO_TX",
            Self::NominalWithoutRadioTx => "NOMINAL_WITHOUT_RADIO_TX",
        }
    }
    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Deploying,
            2 => Self::NominalWithRadioTx,
            3 => Self::NominalWithoutRadioTx,
            _ => Self::BootedAndWaiting,
        }
    }
}

static OPERATION_STATE: AtomicU8 = AtomicU8::new(OperationState::BootedAndWaiting as u8);

pub fn operation_state() -> OperationState {
    OperationState::from_u8(OPERATION_STATE.load(Ordering::Relaxed))
}

/// Set the operation state, logging the change (after updating, so it can go out over the radio).
pub fn set_operation_state_and_log_if_changed(new_state: OperationState, reason: &str) {
    let old = operation_state();
    if old == new_state {
        return;
    }
    OPERATION_STATE.store(new_state as u8, Ordering::Relaxed);
    log_message!(
        LogSystem::Obc,
        LogSeverity::Normal,
        LogSink::ALL,
        "Operation state changed from {} to {} ({}).",
        old.name(),
        new_state.name(),
        reason
    );
}

/// Uptime when a telecommand was last received from the AX100 (0 = never).
pub static AX100_UPTIME_AT_LAST_RECEIVED_KISS_TCMD_MS: AtomicU32 = AtomicU32::new(0);

pub static COMMS_TOTAL_BEACON_COUNT_SINCE_BOOT: AtomicU32 = AtomicU32::new(0);

pub fn get(a: &AtomicU32) -> u32 {
    a.load(Ordering::Relaxed)
}
