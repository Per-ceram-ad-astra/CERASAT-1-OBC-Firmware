//! Boom deployment burn wires. Port of `boom_deploy_drivers/boom_deploy_drivers.c`.

use crate::gpio;

/// C: `BOOM_set_burn_enabled()`. Channel 1 or 2.
pub fn set_burn_enabled(channel: u8, enabled: bool) -> Result<(), ()> {
    gpio::with(|p| {
        match channel {
            1 => p.boom_en_1.set_level(enabled.into()),
            2 => p.boom_en_2.set_level(enabled.into()),
            _ => return Err(()),
        };
        Ok(())
    })
    .unwrap_or(Err(()))
}

/// C: `BOOM_disable_all_burns()`.
pub fn disable_all_burns() {
    gpio::with(|p| {
        p.boom_en_1.set_low();
        p.boom_en_2.set_low();
    });
}
