//! UART ports: blocking transmit, DMA ring-buffered receive, and error tracking.
//!
//! Port of `uart_handler/*`, `debug_tools/debug_uart.c` and `uart_error_tracking.c`. Instead of
//! per-byte RX interrupts, each port receives into a DMA ring buffer, and the code that expects
//! data awaits it (with timeouts).

use core::fmt::Write as _;
use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};

use embassy_stm32::mode::Async;
use embassy_stm32::usart::{self, RingBufferedUartRx, UartTx};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::{Mutex, MutexGuard};
use embassy_time::{Duration, Instant, with_timeout};
use serde::Serialize;

use crate::shared::Shared;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Port {
    /// LPUART1: umbilical/debug/telecommand UART.
    Debug = 0,
    /// USART1
    Mpi = 1,
    /// USART2
    Ax100 = 2,
    /// USART3
    Gnss = 3,
    /// UART4
    Camera = 4,
    /// UART5
    Eps = 5,
}

pub const PORT_COUNT: usize = 6;
pub const ALL_PORTS: [Port; PORT_COUNT] = [
    Port::Debug,
    Port::Mpi,
    Port::Ax100,
    Port::Gnss,
    Port::Camera,
    Port::Eps,
];

impl Port {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Debug => "TELECOMMAND",
            Self::Mpi => "MPI",
            Self::Ax100 => "AX100",
            Self::Gnss => "GNSS",
            Self::Camera => "CAMERA",
            Self::Eps => "EPS",
        }
    }

    /// C: `UART_get_port_handle_by_name()` (case-insensitive; "DEBUG" is an alias).
    pub fn from_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("DEBUG") {
            return Some(Self::Debug);
        }
        ALL_PORTS
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(name))
    }
}

pub type Rx = RingBufferedUartRx<'static>;

static TX: [Shared<UartTx<'static, Async>>; PORT_COUNT] = [const { Shared::uninit() }; PORT_COUNT];
/// RX halves of the ports used in request/response style. The debug and AX100 RX halves are
/// owned by their receive tasks instead.
static RX: [Mutex<CriticalSectionRawMutex, Option<Rx>>; PORT_COUNT] =
    [const { Mutex::new(None) }; PORT_COUNT];

pub fn init_tx(port: Port, tx: UartTx<'static, Async>) {
    TX[port as usize].init(tx);
}

pub async fn init_rx(port: Port, rx: Rx) {
    *RX[port as usize].lock().await = Some(rx);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum UartError {
    /// Port is in use (or not initialized).
    Busy,
    Timeout,
    Hardware,
    InvalidBaudRate,
}

/// Blocking write. Fails with `Busy` if the port is being written by an outer call.
pub fn write(port: Port, data: &[u8]) -> Result<(), UartError> {
    TX[port as usize]
        .try_with(|tx| tx.blocking_write(data).map_err(|_| UartError::Hardware))
        .unwrap_or(Err(UartError::Busy))
}

/// Exclusive access to a port's RX half, for request/response exchanges.
pub async fn lock_rx(port: Port) -> MutexGuard<'static, CriticalSectionRawMutex, Option<Rx>> {
    RX[port as usize].lock().await
}

pub fn try_lock_rx(port: Port) -> Option<MutexGuard<'static, CriticalSectionRawMutex, Option<Rx>>> {
    RX[port as usize].try_lock().ok()
}

/// C: `UART_set_baud_rate()`.
pub async fn set_baud_rate(port: Port, baud: u32) -> Result<(), UartError> {
    if !(1200..=921_600).contains(&baud) {
        return Err(UartError::InvalidBaudRate);
    }
    TX[port as usize]
        .try_with(|tx| tx.set_baudrate(baud).map_err(|_| UartError::Hardware))
        .unwrap_or(Err(UartError::Busy))?;
    if let Some(rx) = RX[port as usize].lock().await.as_mut() {
        rx.set_baudrate(baud).map_err(|_| UartError::Hardware)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- error tracking

/// C: `UART_error_counts_single_subsystem_struct_t`.
#[derive(Serialize)]
pub struct ErrorCounts {
    pub parity: u16,
    pub noise: u16,
    pub frame: u16,
    pub overrun: u16,
    pub dma_transfer: u16,
    pub receiver_timeout: u16,
    pub handler_buffer_full: u16,
}

struct AtomicErrorCounts([AtomicU16; 7]);

static ERRORS: [AtomicErrorCounts; PORT_COUNT] =
    [const { AtomicErrorCounts([const { AtomicU16::new(0) }; 7]) }; PORT_COUNT];

const IDX_PARITY: usize = 0;
const IDX_NOISE: usize = 1;
const IDX_FRAME: usize = 2;
const IDX_OVERRUN: usize = 3;
const IDX_DMA: usize = 4;
const IDX_BUFFER_FULL: usize = 6;

fn bump(port: Port, idx: usize) {
    ERRORS[port as usize].0[idx].fetch_add(1, Ordering::Relaxed);
}

/// Record a receive error from the driver.
pub fn track_error(port: Port, e: usart::Error) {
    let idx = match e {
        usart::Error::Parity => IDX_PARITY,
        usart::Error::Noise => IDX_NOISE,
        usart::Error::Framing => IDX_FRAME,
        usart::Error::Overrun => IDX_OVERRUN,
        _ => IDX_DMA,
    };
    bump(port, idx);
}

/// Record that received data was dropped because a software buffer was full.
pub fn track_buffer_full(port: Port) {
    bump(port, IDX_BUFFER_FULL);
}

pub fn error_counts(port: Port) -> ErrorCounts {
    let c = |i: usize| ERRORS[port as usize].0[i].load(Ordering::Relaxed);
    ErrorCounts {
        parity: c(0),
        noise: c(1),
        frame: c(2),
        overrun: c(3),
        dma_transfer: c(4),
        receiver_timeout: c(5),
        handler_buffer_full: c(6),
    }
}

/// Uptime (ms) of the last byte received on each port.
static LAST_RX_MS: [AtomicU32; PORT_COUNT] = [const { AtomicU32::new(0) }; PORT_COUNT];

pub fn note_rx(port: Port) {
    LAST_RX_MS[port as usize].store(waxsat_obc_logic::timekeeping::uptime_ms(), Ordering::Relaxed);
}

pub fn last_rx_ms(port: Port) -> u32 {
    LAST_RX_MS[port as usize].load(Ordering::Relaxed)
}

// ---------------------------------------------------------------- receive helpers

/// Read whatever arrives within `timeout`. Returns `Ok(0)` on timeout.
pub async fn read_some(port: Port, rx: &mut Rx, buf: &mut [u8], timeout: Duration) -> usize {
    match with_timeout(timeout, rx.read(buf)).await {
        Ok(Ok(n)) => {
            if n > 0 {
                note_rx(port);
            }
            n
        }
        Ok(Err(e)) => {
            track_error(port, e);
            0
        }
        Err(_) => 0,
    }
}

/// Discard any bytes already received.
pub async fn drain(port: Port, rx: &mut Rx) {
    let mut scratch = [0u8; 64];
    while read_some(port, rx, &mut scratch, Duration::from_ticks(0)).await > 0 {}
}

/// Receive into `buf` until it is full, or no byte arrives for `idle_timeout` (after the first),
/// or nothing arrives within `first_byte_timeout`. Returns the number of bytes received.
///
/// # Errors
/// `Timeout` if no byte arrived within `first_byte_timeout`.
pub async fn read_until_idle(
    port: Port,
    rx: &mut Rx,
    buf: &mut [u8],
    first_byte_timeout: Duration,
    idle_timeout: Duration,
) -> Result<usize, UartError> {
    let mut n = 0;
    let start = Instant::now();
    while n < buf.len() {
        let timeout = if n == 0 {
            first_byte_timeout
                .checked_sub(start.elapsed())
                .unwrap_or(Duration::from_ticks(0))
        } else {
            idle_timeout
        };
        let got = read_some(port, rx, &mut buf[n..], timeout).await;
        if got == 0 {
            break;
        }
        n += got;
    }
    if n == 0 {
        Err(UartError::Timeout)
    } else {
        Ok(n)
    }
}

// ---------------------------------------------------------------- debug printing

/// Write straight to the LPUART1 (debug UART) registers, bypassing the driver. For the panic
/// and fault handlers: the driver may be mid-transfer, and `Shared` refuses access from an
/// exception. Each wait is bounded, so an unconfigured UART gives up instead of hanging.
pub fn emergency_debug_write(data: &[u8]) {
    let lp = embassy_stm32::pac::LPUART1;
    let wait = |ready: &dyn Fn() -> bool| (0..200_000u32).any(|_| ready());
    for &b in data {
        if !wait(&|| lp.isr().read().txe()) {
            return;
        }
        lp.tdr().write(|w| w.set_dr(u16::from(b)));
    }
    let _ = wait(&|| lp.isr().read().tc()); // Let the last byte out before a reset.
}

/// `core::fmt` adapter for [`emergency_debug_write`].
pub struct EmergencyDebugWriter;

impl core::fmt::Write for EmergencyDebugWriter {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        emergency_debug_write(s.as_bytes());
        Ok(())
    }
}

/// C: `DEBUG_uart_print_str()`.
pub fn debug_print(s: &str) {
    let _ = write(Port::Debug, s.as_bytes());
}

/// `core::fmt` adapter for the debug UART.
pub struct DebugWriter;

impl core::fmt::Write for DebugWriter {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        debug_print(s);
        Ok(())
    }
}

/// `debug_println!("x={}", x)`: formatted print to the umbilical UART, without logging.
#[macro_export]
macro_rules! debug_print {
    ($($arg:tt)*) => {{
        use core::fmt::Write as _;
        let _ = write!($crate::uart::DebugWriter, $($arg)*);
    }};
}

/// C: `DEBUG_uart_print_mixed_array()`: hex line, then printable-ASCII line.
pub fn debug_print_mixed_array(data: &[u8], prefix: &str) {
    let mut w = DebugWriter;
    let _ = write!(w, "{} ({}B, hex): ", prefix, data.len());
    for b in data {
        let _ = write!(w, "{b:02X} ");
    }
    let _ = write!(w, "\n{} ({}B, raw): ", prefix, data.len());
    for &b in data {
        let c = if b.is_ascii_graphic() || b == b' ' {
            b as char
        } else {
            ' '
        };
        let _ = write!(w, " {c} ");
    }
    debug_print("\n");
}
