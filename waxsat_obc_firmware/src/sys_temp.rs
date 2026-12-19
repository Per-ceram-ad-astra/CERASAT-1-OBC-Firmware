//! System thermal info. Port of `system/system_temperature.c`.

use waxsat_obc_logic::antenna::raw_temp_to_cc;
use waxsat_obc_logic::eps::{EpsChannel, battery_voltage_to_percent};
use embassy_time::Timer;
use serde::Serialize;

use crate::antenna::{self, Bus};
use crate::{eps, obc};

/// C's marker for "couldn't read".
const ERR: i32 = -99999;

#[derive(Serialize)]
pub struct SystemThermalInfo {
    obc_temperature_cC: i32,
    /// Bus A, bus B.
    ant_temperature_cC: [i32; 2],
    solar_panel_input_cW: [i32; 4],
    solar_panel_output_total_cW: i32,
    eps_battery_percent: f32,
    /// 2 if unknown.
    battery_heater_active: u8,
    battery_sensor_temp_cC: [i32; 2],
}

/// C: `SYS_TEMP_get_raw_thermal_info()` + `SYS_TEMP_pack_to_system_thermal_info()`.
pub async fn get_all_system_thermal_info() -> Result<SystemThermalInfo, u8> {
    let ant_power = eps::set_channel_enabled(EpsChannel::UhfAntennaDeploy3v3, true).await;
    Timer::after_millis(2000).await;
    let ant = |bus| match ant_power {
        Ok(()) => antenna::measure_temp(bus).map_or(ERR, |raw| i32::from(raw_temp_to_cc(raw))),
        Err(_) => ERR,
    };
    let ant_temperature_cC = [ant(Bus::A), ant(Bus::B)];
    let obc_temperature_cC = obc::temp_get_temperature_cc().await;

    let (solar_panel_input_cW, solar_panel_output_total_cW) =
        match eps::get_pcu_housekeeping(true).await {
            Ok(pcu) => {
                #[allow(clippy::cast_possible_truncation)]
                let input = pcu.conditioning_channel_info_each_channel.map(|c| {
                    (f32::from(c.volt_in_mppt_mv) * f32::from(c.curr_in_mppt_ma) * 1e-4) as i32
                });
                (input, pcu.total_power_output_cw())
            }
            Err(_) => ([ERR; 4], ERR),
        };
    let (eps_battery_percent, battery_heater_active, battery_sensor_temp_cC) =
        match eps::get_pbu_housekeeping(false).await {
            Ok(pbu) => {
                let b = &pbu.battery_pack_info_each_pack[0];
                let t = b.battery_temperature_each_sensor_cc;
                (
                    battery_voltage_to_percent(b),
                    ((b.bp_status_bitfield >> 12) & 1) as u8,
                    [i32::from(t[1]), i32::from(t[2])],
                )
            }
            Err(_) => (ERR as f32, 2, [-9999; 2]),
        };

    eps::set_channel_enabled(EpsChannel::UhfAntennaDeploy3v3, false)
        .await
        .map_err(|_| 1u8)?;
    Ok(SystemThermalInfo {
        obc_temperature_cC,
        ant_temperature_cC,
        solar_panel_input_cW,
        solar_panel_output_total_cW,
        eps_battery_percent,
        battery_heater_active,
        battery_sensor_temp_cC,
    })
}
