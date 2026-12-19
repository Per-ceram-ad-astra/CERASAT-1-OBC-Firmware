//! I2C, UART and OBC-hardware telecommands. Port of `i2c_telecommand_defs.c`,
//! `uart_telelecommand_defs.c`, `uart_error_tracking_telecommands.c` and
//! `obc_systems_telecommand_defs.c`.

use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_telecommands::args::hw::*;
use embassy_time::{Duration, Timer};
use serde::Serialize;
use serde::ser::SerializeMap;

use super::{Hex, OwnedMessage, Response, TcmdResult, parse_hex, respond};
use crate::i2c::{self, ProbeState};
use crate::uart::{self, Port};
use crate::{obc, tcmd_err};

fn scan(bus: u8) -> TcmdResult<[ProbeState; 128]> {
    let b = i2c::bus(bus).ok_or_else(|| tcmd_err!(1, "Enter a valid I2C bus!"))?;
    let mut states = [ProbeState::Error; 128];
    for (addr, s) in states.iter_mut().enumerate() {
        *s = i2c::probe(b, addr as u8);
    }
    Ok(states)
}

/// `{"majority_state":"ERROR","0x48":"OK",...}`: only the addresses that differ from the majority.
pub struct ScanSummary([ProbeState; 128]);

impl Serialize for ScanSummary {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use core::fmt::Write;
        let all = [
            ProbeState::Ok,
            ProbeState::Error,
            ProbeState::Busy,
            ProbeState::Timeout,
        ];
        let majority = all
            .into_iter()
            .max_by_key(|st| {
                (
                    self.0.iter().filter(|x| *x == st).count(),
                    core::cmp::Reverse(*st as u8),
                )
            })
            .unwrap_or(ProbeState::Ok);
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("majority_state", &majority)?;
        for (addr, st) in self.0.iter().enumerate().filter(|(_, st)| **st != majority) {
            let mut key: heapless::String<4> = heapless::String::new();
            let _ = write!(key, "0x{addr:02X}");
            m.serialize_entry(key.as_str(), st)?;
        }
        m.end()
    }
}

pub fn scan_i2c_bus(a: &I2cBusArgs) -> TcmdResult<ScanSummary> {
    scan(a.bus).map(ScanSummary)
}

#[derive(Serialize)]
pub struct VerboseScan {
    /// Addresses that ACKed.
    ok: heapless::Vec<u8, 128>,
    success: u8,
    error: u8,
    timeout: u8,
    busy: u8,
}

pub fn scan_i2c_bus_verbose(a: &I2cBusArgs) -> TcmdResult<VerboseScan> {
    let states = scan(a.bus)?;
    let count = |x| states.iter().filter(|s| **s == x).count() as u8;
    Ok(VerboseScan {
        ok: (0u8..128)
            .filter(|&i| states[usize::from(i)] == ProbeState::Ok)
            .collect(),
        success: count(ProbeState::Ok),
        error: count(ProbeState::Error),
        timeout: count(ProbeState::Timeout),
        busy: count(ProbeState::Busy),
    })
}

fn port(name: &str) -> TcmdResult<Port> {
    Port::from_name(name).ok_or_else(|| tcmd_err!(2, "Invalid UART port: {}", name))
}

fn send(p: Port, data: &[u8]) -> TcmdResult<OwnedMessage> {
    uart::write(p, data).map_err(|e| tcmd_err!(3, "Error transmitting data: {:?}", e))?;
    Ok(OwnedMessage::new(format_args!(
        "Successfully transmitted {} byte(s)",
        data.len()
    )))
}

pub fn uart_send_hex(a: &UartSendHexArgs<'_>) -> TcmdResult<OwnedMessage> {
    let mut buf = [0u8; 500];
    let data = parse_hex(a.data_hex, &mut buf)?;
    send(port(a.port)?, data)
}

pub fn uart_send_str(a: &UartSendStrArgs<'_>) -> TcmdResult<OwnedMessage> {
    send(port(a.port)?, a.data.as_bytes())
}

/// Max response bytes returned (as hex) by `uart_send_hex_get_response_hex`.
// shortcut: the C buffered 5120 bytes (and only logged them); 2048 fits one response.
const MAX_UART_RESPONSE: usize = 2048;
const UART_RX_TIMEOUT: Duration = Duration::from_millis(3000);

pub async fn uart_send_hex_get_response_hex(a: &UartSendHexArgs<'_>, out: &mut Response) -> u8 {
    #[derive(Serialize)]
    struct R<'a> {
        rx_hex: Hex<'a>,
    }
    let mut tx = [0u8; 500];
    let mut rx = [0u8; MAX_UART_RESPONSE];
    let r = async {
        let data = parse_hex(a.data_hex, &mut tx)?;
        let p = port(a.port)?;
        if p == Port::Mpi {
            let n = crate::mpi::send_command_get_response(data, &mut rx)
                .await
                .map_err(|e| tcmd_err!(e.tcmd_code(), "MPI exchange failed: {:?}", e))?;
            return Ok(n);
        }
        let mut guard = uart::lock_rx(p).await;
        let rx_half = guard
            .as_mut()
            .ok_or_else(|| tcmd_err!(2, "Port {} does not support receiving here", p.name()))?;
        uart::drain(p, rx_half).await;
        uart::write(p, data).map_err(|e| {
            tcmd_err!(
                3,
                "Failed to transmit {} bytes to {}: {:?}",
                data.len(),
                p.name(),
                e
            )
        })?;
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Normal,
            LogSink::ALL,
            "Transmitted {} byte(s) to {}.",
            data.len(),
            p.name()
        );
        let n = uart::read_until_idle(p, rx_half, &mut rx, UART_RX_TIMEOUT, UART_RX_TIMEOUT)
            .await
            .map_err(|_| {
                tcmd_err!(
                    4,
                    "No response received from {}. Timeout waiting for 1st byte.",
                    p.name()
                )
            })?;
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Normal,
            LogSink::ALL,
            "Received {} byte(s) from {}.",
            n,
            p.name()
        );
        Ok(n)
    }
    .await;
    respond(
        out,
        r.map(|n| R {
            rx_hex: Hex(&rx[..n]),
        }),
    )
}

/// Milliseconds since the last byte on each port (-99 if never).
pub struct LastRxTimes;

impl Serialize for LastRxTimes {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let now = waxsat_obc_logic::timekeeping::uptime_ms();
        let mut m = s.serialize_map(None)?;
        for (name, p) in [
            ("debug", Port::Debug),
            ("mpi", Port::Mpi),
            ("ax100", Port::Ax100),
            ("camera", Port::Camera),
            ("eps", Port::Eps),
            ("gnss", Port::Gnss),
        ] {
            let last = uart::last_rx_ms(p);
            m.serialize_entry(
                name,
                &if last == 0 {
                    -99
                } else {
                    now.wrapping_sub(last) as i32
                },
            )?;
        }
        m.end()
    }
}

pub fn uart_get_last_rx_times_json() -> TcmdResult<LastRxTimes> {
    Ok(LastRxTimes)
}

pub struct AllErrors;

impl Serialize for AllErrors {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        for (name, p) in [
            ("mpi_errors", Port::Mpi),
            ("ax100_errors", Port::Ax100),
            ("gnss_errors", Port::Gnss),
            ("camera_errors", Port::Camera),
            ("eps_errors", Port::Eps),
            ("telecommand_errors", Port::Debug),
        ] {
            m.serialize_entry(name, &uart::error_counts(p))?;
        }
        m.end()
    }
}

pub fn uart_get_errors_json() -> TcmdResult<AllErrors> {
    Ok(AllErrors)
}

pub async fn uart_set_baud_rate(a: &UartSetBaudRateArgs<'_>) -> TcmdResult<OwnedMessage> {
    let p = Port::from_name(a.port)
        .ok_or_else(|| tcmd_err!(101, "Invalid UART port requested: {}", a.port))?;
    uart::set_baud_rate(p, a.baud_rate).await.map_err(|e| {
        tcmd_err!(
            1,
            "Failed to set baud rate for {} to {}: {:?}",
            a.port,
            a.baud_rate,
            e
        )
    })?;
    Ok(OwnedMessage::new(format_args!(
        "Successfully set {} baud rate to {}.",
        a.port, a.baud_rate
    )))
}

#[derive(Serialize)]
pub struct TemperatureComplex {
    /// Degrees C times `scaling_factor`.
    temperature: i32,
    scaling_factor: u32,
}

pub async fn obc_read_temperature_complex(
    a: &ObcReadTemperatureComplexArgs,
) -> TcmdResult<TemperatureComplex> {
    let (delay_ms, scaling_factor) =
        obc::temp_set_precision(a.precision_bits).map_err(|e| match e {
            2 => tcmd_err!(
                2,
                "Invalid temperature precision provided. Arg must be in range 9-12."
            ),
            _ => tcmd_err!(1, "Error writing config register."),
        })?;
    Timer::after_millis(u64::from(delay_ms)).await;
    let temperature =
        obc::temp_read_temperature().map_err(|_| tcmd_err!(3, "Temperature read fail!"))?;
    Ok(TemperatureComplex {
        temperature,
        scaling_factor,
    })
}

#[derive(Serialize)]
pub struct Temperature {
    obc_temperature_cC: i32,
}

pub async fn obc_read_temperature() -> TcmdResult<Temperature> {
    let t = obc::temp_get_temperature_cc().await;
    if t == obc::TEMP_ERROR_CC {
        return Err(tcmd_err!(1, "Temperature read fail! Temperature: {} cC", t));
    }
    Ok(Temperature {
        obc_temperature_cC: t,
    })
}

#[derive(Serialize)]
pub struct Vbat {
    vbat_voltage_mV: i16,
}

pub fn obc_adc_read_vbat_voltage() -> TcmdResult<Vbat> {
    let v = obc::read_vbat_with_adc_mv();
    if v == -9999 {
        return Err(tcmd_err!(1, "VBAT ADC read error."));
    }
    Ok(Vbat { vbat_voltage_mV: v })
}

/// Not supported: Embassy's time driver is configured for the boot clock and can't be re-timed at
/// runtime. Build with the HSE clock config instead (see `main.rs` clock setup).
pub fn obc_set_stm32_sysclk_to_hse() -> TcmdResult<OwnedMessage> {
    Err(tcmd_err!(
        1,
        "Runtime switch to HSE is not supported; SYSCLK is {} Hz. Rebuild with the HSE clock config.",
        obc::sys_clock_hz()
    ))
}
