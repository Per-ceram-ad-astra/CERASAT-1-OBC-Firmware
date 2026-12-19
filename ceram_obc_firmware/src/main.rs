//! CERAM-SAT-1 OBC firmware (STM32L4R5ZI), on Embassy.
//!
//! Port of CTS-SAT-1-OBC-Firmware's `main.c`, with the FreeRTOS tasks as Embassy tasks on one
//! thread-mode executor.

#![no_std]
#![no_main]
// `TcmdError` holds its formatted message inline: there is no heap to box it into.
#![allow(clippy::result_large_err)]
#![allow(non_upper_case_globals)]
// JSON field names keep the C units casing (`temperature_cC`, `boom_1_mA`).
#![allow(non_snake_case)]

use core::fmt::Write as _;

use embassy_executor::Spawner;
use embassy_stm32::adc::Adc;
use embassy_stm32::gpio::{Input, Level, Output, Pull, Speed};
use embassy_stm32::i2c::{self as hal_i2c, I2c};
use embassy_stm32::spi::{self, Spi};
use embassy_stm32::time::Hertz;
use embassy_stm32::usart::{self, Uart};
use embassy_stm32::{bind_interrupts, dma, peripherals, rng, wdg};
use static_cell::StaticCell;

use ceram_obc_logic::log::{LogSeverity, LogSink, LogSystem, SinkHandlers};
use ceram_obc_logic::{config, log, log_message, timekeeping};

mod adcs;
mod antenna;
mod blob;
mod boom;
mod camera;
mod comms;
mod crypto;
mod eps;
mod executor;
mod flash;
mod fs;
mod gnss;
mod gpio;
mod i2c;
mod internal_flash;
mod mpi;
mod obc;
mod self_check;
mod shared;
mod state;
mod sys_temp;
mod tasks;
mod tcmd;
mod uart;
mod upkeep;
mod watchdog;

bind_interrupts!(struct Irqs {
    LPUART1 => usart::InterruptHandler<peripherals::LPUART1>;
    USART1 => usart::InterruptHandler<peripherals::USART1>;
    USART2 => usart::InterruptHandler<peripherals::USART2>;
    USART3 => usart::InterruptHandler<peripherals::USART3>;
    UART4 => usart::InterruptHandler<peripherals::UART4>;
    UART5 => usart::InterruptHandler<peripherals::UART5>;
    DMA1_CHANNEL1 => dma::InterruptHandler<peripherals::DMA1_CH1>;
    DMA1_CHANNEL2 => dma::InterruptHandler<peripherals::DMA1_CH2>;
    DMA1_CHANNEL3 => dma::InterruptHandler<peripherals::DMA1_CH3>;
    DMA1_CHANNEL4 => dma::InterruptHandler<peripherals::DMA1_CH4>;
    DMA1_CHANNEL5 => dma::InterruptHandler<peripherals::DMA1_CH5>;
    DMA1_CHANNEL6 => dma::InterruptHandler<peripherals::DMA1_CH6>;
    DMA1_CHANNEL7 => dma::InterruptHandler<peripherals::DMA1_CH7>;
    DMA2_CHANNEL1 => dma::InterruptHandler<peripherals::DMA2_CH1>;
    DMA2_CHANNEL2 => dma::InterruptHandler<peripherals::DMA2_CH2>;
    DMA2_CHANNEL3 => dma::InterruptHandler<peripherals::DMA2_CH3>;
    DMA2_CHANNEL4 => dma::InterruptHandler<peripherals::DMA2_CH4>;
    DMA2_CHANNEL5 => dma::InterruptHandler<peripherals::DMA2_CH5>;
    RNG => rng::InterruptHandler<peripherals::RNG>;
});

fn uart_config(baud: u32) -> usart::Config {
    let mut c = usart::Config::default();
    c.baudrate = baud;
    c
}

/// Leak a buffer for a DMA ring.
macro_rules! dma_buf {
    ($n:expr) => {{
        static BUF: StaticCell<[u8; $n]> = StaticCell::new();
        BUF.init([0; $n])
    }};
}

fn embassy_uptime_ms() -> u32 {
    #[allow(clippy::cast_possible_truncation)]
    let ms = embassy_time::Instant::now().as_millis() as u32;
    ms
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // First, so a probe sees output (and panics) before anything else is set up. The default
    // mode drops output when the buffer is full, so this never blocks without a probe attached.
    rtt_target::rtt_init_print!();
    rtt_target::rprintln!("RTT up. Booting CERAM-SAT-1 OBC...");

    // Clocks: HSI 16 MHz as SYSCLK (as in the C firmware); HSI48 for the RNG.
    let mut cfg = embassy_stm32::Config::default();
    {
        use embassy_stm32::rcc::*;
        cfg.rcc.hsi = true;
        cfg.rcc.sys = Sysclk::HSI;
        cfg.rcc.hsi48 = Some(Hsi48Config {
            sync_from_usb: false,
        });
        cfg.rcc.mux.clk48sel = mux::Clk48sel::HSI48;
        cfg.rcc.mux.adcsel = mux::Adcsel::SYS;
    }
    let p = embassy_stm32::init(cfg);

    timekeeping::set_uptime_source(embassy_uptime_ms);
    config::init_str_defaults();

    // ---- UARTs ----
    macro_rules! uart {
        ($port:expr, $peri:expr, $rx:expr, $tx:expr, $txdma:expr, $rxdma:expr, $baud:expr, $rxbuf:expr) => {{
            let u = Uart::new($peri, $rx, $tx, $txdma, $rxdma, Irqs, uart_config($baud)).unwrap();
            let (tx, rx) = u.split();
            uart::init_tx($port, tx);
            rx.into_ring_buffered($rxbuf)
        }};
    }
    let debug_rx = uart!(
        uart::Port::Debug,
        p.LPUART1,
        p.PG8,
        p.PG7,
        p.DMA1_CH1,
        p.DMA1_CH2,
        115_200,
        dma_buf!(1024)
    );
    let mpi_rx = uart!(
        uart::Port::Mpi,
        p.USART1,
        p.PA10,
        p.PA9,
        p.DMA1_CH3,
        p.DMA1_CH4,
        230_400,
        dma_buf!(16384)
    );
    let ax100_rx = uart!(
        uart::Port::Ax100,
        p.USART2,
        p.PD6,
        p.PD5,
        p.DMA1_CH5,
        p.DMA1_CH6,
        230_400,
        dma_buf!(2048)
    );
    let gnss_rx = uart!(
        uart::Port::Gnss,
        p.USART3,
        p.PC5,
        p.PC4,
        p.DMA1_CH7,
        p.DMA2_CH1,
        115_200,
        dma_buf!(4096)
    );
    let camera_rx = uart!(
        uart::Port::Camera,
        p.UART4,
        p.PA1,
        p.PA0,
        p.DMA2_CH2,
        p.DMA2_CH3,
        115_200,
        dma_buf!(16384)
    );
    let eps_rx = uart!(
        uart::Port::Eps,
        p.UART5,
        p.PD2,
        p.PC12,
        p.DMA2_CH4,
        p.DMA2_CH5,
        115_200,
        dma_buf!(1024)
    );
    uart::init_rx(uart::Port::Mpi, mpi_rx).await;
    uart::init_rx(uart::Port::Gnss, gnss_rx).await;
    uart::init_rx(uart::Port::Camera, camera_rx).await;
    uart::init_rx(uart::Port::Eps, eps_rx).await;

    // Logging sinks.
    log::set_sink_handlers(SinkHandlers {
        umbilical_uart: uart::debug_print,
        uhf_radio: comms::downlink_log_message,
        file: fs::log_file_sink,
        rtt: rtt_sink,
    });
    uart::debug_print(
        "\n\n========================= Booting CERAM-SAT-1 OBC =========================\n",
    );
    let _ = write!(
        uart::DebugWriter,
        "Reset reason: {}\n",
        obc::get_reset_cause().name()
    );

    // ---- GPIO ----
    obc::PINS.init(obc::Pins {
        led_devkit: Output::new(p.PB7, Level::Low, Speed::Low),
        led_gp1: Output::new(p.PE2, Level::Low, Speed::Low),
        rbf: Input::new(p.PB14, Pull::None),
    });
    // Camera enable: high at boot (C: main.c).
    core::mem::forget(Output::new(p.PA2, Level::High, Speed::Low));
    gpio::PINS.init(gpio::Pins {
        led_gp2: Output::new(p.PE3, Level::Low, Speed::Low),
        led_gp3: Output::new(p.PE4, Level::Low, Speed::Low),
        boom_en_1: Output::new(p.PA3, Level::Low, Speed::Low),
        boom_en_2: Output::new(p.PA4, Level::Low, Speed::Low),
        mpi_en_tx: Output::new(p.PG5, Level::Low, Speed::Low),
        mpi_nen_rx: Output::new(p.PG4, Level::High, Speed::Low),
        uhf_ctrl: Output::new(p.PB12, Level::Low, Speed::Low),
        gnss_pps: Input::new(p.PA6, Pull::None),
    });

    // ---- I2C (blocking, ~100 kHz as in the C firmware) ----
    let mut i2c_cfg = hal_i2c::Config::default();
    i2c_cfg.frequency = Hertz::khz(100);
    i2c::I2C1.init(I2c::new_blocking(p.I2C1, p.PG14, p.PG13, i2c_cfg));
    i2c::I2C2.init(I2c::new_blocking(p.I2C2, p.PF1, p.PF0, i2c_cfg));
    i2c::I2C3.init(I2c::new_blocking(p.I2C3, p.PC0, p.PC1, i2c_cfg));
    i2c::I2C4.init(I2c::new_blocking(p.I2C4, p.PD12, p.PD13, i2c_cfg));

    // ---- SPI1 + flash chip selects ----
    let mut spi_cfg = spi::Config::default();
    spi_cfg.frequency = Hertz::mhz(8);
    spi_cfg.mode = spi::MODE_0;
    flash::FLASH.init(flash::NandFlash {
        spi: Spi::new_blocking(p.SPI1, p.PE13, p.PE15, p.PE14, spi_cfg),
        cs: [
            Output::new(p.PE7, Level::High, Speed::VeryHigh),
            Output::new(p.PG1, Level::High, Speed::VeryHigh),
            Output::new(p.PG0, Level::High, Speed::VeryHigh),
            Output::new(p.PF15, Level::High, Speed::VeryHigh),
            Output::new(p.PE9, Level::High, Speed::VeryHigh),
            Output::new(p.PE8, Level::High, Speed::VeryHigh),
        ],
    });

    // ---- ADC, RNG ----
    obc::VBAT_ADC.init(obc::VbatAdc {
        adc: Adc::new(p.ADC1),
        pin: p.PC2,
    });
    crypto::RNG.init(rng::Rng::new(p.RNG, Irqs));

    // ---- Watchdog ----
    watchdog::start(wdg::IndependentWatchdog::new(p.IWDG, watchdog::TIMEOUT_US));

    // ---- Filesystem, then the rest of system init (C: main.c order) ----
    fs::init();
    upkeep::system_bootup().await;

    log_message!(
        LogSystem::Obc,
        LogSeverity::Normal,
        LogSink::ALL,
        "Starting tasks."
    );
    spawner.spawn(tasks::heartbeat().unwrap());
    spawner.spawn(tasks::handle_uart_telecommands(debug_rx).unwrap());
    spawner.spawn(tasks::handle_ax100_kiss_telecommands(ax100_rx).unwrap());
    spawner.spawn(tasks::execute_telecommands().unwrap());
    spawner.spawn(mpi::service_write_mpi_data().unwrap());
    spawner.spawn(eps::service_eps_watchdog().unwrap());
    spawner.spawn(comms::bulk_downlink_task().unwrap());
    spawner.spawn(upkeep::bootup_operation_fsm().unwrap());
    spawner.spawn(upkeep::background_upkeep().unwrap());
}

fn rtt_sink(msg: &str) {
    rtt_target::rprint!("{}", msg);
}

/// Set by the first panic or fault. A second one (e.g. a fault inside RTT's own printing) resets at once.
static DYING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn reset_if_already_dying() {
    if DYING.swap(true, core::sync::atomic::Ordering::Relaxed) {
        cortex_m::peripheral::SCB::sys_reset();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    reset_if_already_dying();
    // Raw UART first: it works even if the panic came from the UART driver or from RTT.
    let _ = write!(uart::EmergencyDebugWriter, "\nPANIC: {info}\n");
    rtt_target::rprintln!("\nPANIC: {}", info);
    cortex_m::peripheral::SCB::sys_reset();
}

/// C: `HardFault_Handler()`. MemManage/BusFault/UsageFault aren't enabled, so they escalate here.
/// Logs to the raw debug UART and RTT only: the radio and file sinks need `Shared` state, which
/// is off-limits in an exception (and may be what faulted). Then resets, like the C handler.
#[cortex_m_rt::exception]
unsafe fn HardFault(ef: &cortex_m_rt::ExceptionFrame) -> ! {
    reset_if_already_dying();
    // SAFETY: reading the fault status/address registers has no side effects.
    let scb = unsafe { &*cortex_m::peripheral::SCB::PTR };
    let mut msg: heapless::String<192> = heapless::String::new();
    let _ = write!(
        msg,
        "\nHardFault_Handler() -> pc=0x{:08X} lr=0x{:08X} xpsr=0x{:08X} cfsr=0x{:08X} hfsr=0x{:08X} mmfar=0x{:08X} bfar=0x{:08X}\n",
        ef.pc(),
        ef.lr(),
        ef.xpsr(),
        scb.cfsr.read(),
        scb.hfsr.read(),
        scb.mmfar.read(),
        scb.bfar.read(),
    );
    for _ in 0..3 {
        uart::emergency_debug_write(msg.as_bytes());
    }
    rtt_target::rprint!("{}", msg.as_str());
    cortex_m::peripheral::SCB::sys_reset();
}
