//! Miscellaneous GPIOs not owned by a specific driver module.

use embassy_stm32::gpio::{Input, Output};

use crate::shared::Shared;

pub struct Pins {
    pub led_gp2: Output<'static>,
    pub led_gp3: Output<'static>,
    /// Boom deployment enables (PA3, PA4).
    pub boom_en_1: Output<'static>,
    pub boom_en_2: Output<'static>,
    /// MPI transceiver: TX enable (PG5), RX not-enable (PG4).
    pub mpi_en_tx: Output<'static>,
    pub mpi_nen_rx: Output<'static>,
    /// RF switch control (PB12).
    pub uhf_ctrl: Output<'static>,
    pub gnss_pps: Input<'static>,
}

pub static PINS: Shared<Pins> = Shared::uninit();

pub fn with<R>(f: impl FnOnce(&mut Pins) -> R) -> Option<R> {
    PINS.try_with(f)
}
