//! STM32 internal flash and task-introspection telecommands. Port of
//! `stm32_internal_flash_telecommand_defs.c` and `freertos_telecommand_defs.c`.

use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_telecommands::args::stm32::*;
use serde::Serialize;

use super::{Hex, Message, OwnedMessage, TcmdResult, parse_hex};
use crate::internal_flash::{self, OptionBytes, PAGE_SIZE};
use crate::{crypto, fs, tcmd_err};
use waxsat_obc_logic::timekeeping;

/// Tasks spawned in `main`. shortcut: hand-kept list (Embassy has no task registry), update with main.rs.
const TASK_NAMES: &[&str] = &[
    "heartbeat",
    "handle_uart_telecommands",
    "handle_ax100_kiss_telecommands",
    "execute_telecommands",
    "service_write_mpi_data",
    "service_eps_watchdog",
    "bulk_downlink_task",
    "bootup_operation_fsm",
    "background_upkeep",
];

#[derive(Serialize)]
pub struct TaskList {
    number_of_tasks: usize,
    total_run_time: u32,
}

pub fn freetos_list_tasks_jsonl() -> TcmdResult<TaskList> {
    for name in TASK_NAMES {
        log_message!(
            LogSystem::Telecommand,
            LogSeverity::Normal,
            LogSink::ALL,
            "{{\"task_name\":\"{}\",\"state\":\"spawned\"}}",
            name
        );
    }
    Ok(TaskList {
        number_of_tasks: TASK_NAMES.len(),
        total_run_time: timekeeping::uptime_ms(),
    })
}

/// Use about `n` bytes of stack, 1 KiB per frame.
#[inline(never)]
fn use_stack(n: u32) -> u32 {
    let buf = core::hint::black_box([42u8; 1024]);
    let sum = buf.iter().map(|&b| u32::from(b)).sum::<u32>();
    if n > 1024 {
        sum.wrapping_add(use_stack(n - 1024))
    } else {
        sum
    }
}

pub fn freertos_demo_stack_usage(a: &DemoStackUsageArgs) -> TcmdResult<OwnedMessage> {
    if a.num_bytes > 1_000_000 {
        return Err(tcmd_err!(2, "num_bytes too large. Must be <=1_000_000."));
    }
    let sum = use_stack(a.num_bytes);
    Ok(OwnedMessage::new(format_args!(
        "Used {} bytes of stack (sum {}).",
        a.num_bytes, sum
    )))
}

#[derive(Serialize)]
pub struct FlashRead {
    data_hex: Hex<'static>,
}

pub fn stm32_internal_flash_read(a: &Stm32FlashReadArgs) -> TcmdResult<FlashRead> {
    if a.num_bytes > 2048 {
        return Err(tcmd_err!(2, "num_bytes must be <= 2048."));
    }
    let data = internal_flash::read(a.address, a.num_bytes)
        .ok_or_else(|| tcmd_err!(3, "Error: address out of range."))?;
    Ok(FlashRead {
        data_hex: Hex(data),
    })
}

pub fn stm32_internal_flash_write(a: &Stm32FlashWriteArgs<'_>) -> TcmdResult<Message<'static>> {
    let mut buf = [0u8; PAGE_SIZE];
    let data = parse_hex(a.data_hex, &mut buf)
        .map_err(|_| tcmd_err!(2, "Error parsing data_hex (max {} bytes).", PAGE_SIZE))?;
    internal_flash::write(a.address, data).map_err(|e| tcmd_err!(1, "{}", e.message()))?;
    Ok(Message { message: "Success" })
}

pub fn stm32_internal_flash_page_erase(
    a: &Stm32FlashPageEraseArgs,
) -> TcmdResult<Message<'static>> {
    if a.bank != 1 && a.bank != 2 {
        return Err(tcmd_err!(
            1,
            "Error: Only valid options for flash banks: 1 or 2, got: {}",
            a.bank
        ));
    }
    internal_flash::page_erase(a.bank, a.start_page, a.num_pages).map_err(|e| {
        tcmd_err!(
            1,
            "Error erasing pages: {} -> {}, error: {}",
            a.start_page,
            u32::from(a.start_page) + u32::from(a.num_pages),
            e
        )
    })?;
    Ok(Message { message: "Success" })
}

pub fn stm32_internal_flash_bank_erase(a: &Stm32FlashBankArgs) -> TcmdResult<OwnedMessage> {
    if a.bank != 1 && a.bank != 2 {
        return Err(tcmd_err!(
            2,
            "Error: Only valid options for flash banks: 1 or 2, got: {}",
            a.bank
        ));
    }
    internal_flash::bank_erase(a.bank)
        .map_err(|e| tcmd_err!(3, "Error erasing bank {}: {}", a.bank, e))?;
    Ok(OwnedMessage::new(format_args!(
        "Successfully erased flash bank: {}",
        a.bank
    )))
}

pub fn stm32_internal_flash_get_option_bytes() -> TcmdResult<OptionBytes> {
    Ok(internal_flash::option_bytes())
}

#[derive(Serialize)]
pub struct ActiveBank {
    active_bank: u8,
}

pub fn stm32_internal_flash_get_active_flash_bank() -> TcmdResult<ActiveBank> {
    Ok(ActiveBank {
        active_bank: internal_flash::active_bank(),
    })
}

pub fn stm32_internal_flash_set_active_flash_bank(
    a: &Stm32FlashBankArgs,
) -> TcmdResult<Message<'static>> {
    internal_flash::set_active_bank(a.bank)
        .map_err(|e| tcmd_err!(2, "Error changing flash bank: {}", e))?;
    Ok(Message { message: "Success" })
}

pub fn stm32_internal_flash_write_file_to_internal_flash(
    a: &Stm32FlashWriteFileArgs<'_>,
) -> TcmdResult<OwnedMessage> {
    if a.num_bytes as usize > PAGE_SIZE {
        return Err(tcmd_err!(
            3,
            "Error: Write length too large. Max is {} bytes.",
            PAGE_SIZE
        ));
    }
    if internal_flash::bank_of_range(a.address, 1) == 0 {
        return Err(tcmd_err!(
            6,
            "Error: Address 0x{:08X} is not in the main flash memory region.",
            a.address
        ));
    }
    log_message!(
        LogSystem::Obc, // C: LOG_SYSTEM_ALL
        LogSeverity::Debug,
        LogSink::ALL,
        "Writing {} bytes from file '{}' to internal flash at address 0x{:08X}, read_offset {}",
        a.num_bytes,
        a.file_path,
        a.address,
        a.file_offset
    );
    let mut buf = [0u8; PAGE_SIZE];
    let n = match fs::with(|f| {
        f.read_file(a.file_path, a.file_offset, &mut buf[..a.num_bytes as usize])
    }) {
        Ok(n) if n > 0 => n,
        Ok(_) => return Err(tcmd_err!(7, "Error reading file: empty")),
        Err(e) => return Err(tcmd_err!(7, "Error reading file: {}", e)),
    };
    internal_flash::write(a.address, &buf[..n]).map_err(|e| tcmd_err!(8, "{}", e.message()))?;
    Ok(OwnedMessage::new(format_args!(
        "Successfully wrote {} (0x{:08X}) bytes from file '{}' to internal flash at address 0x{:08X}",
        n, n, a.file_path, a.address
    )))
}

#[derive(Serialize)]
pub struct FlashSha256 {
    sha256: heapless::String<64>,
    offset: u32,
    length: u32,
    bank: u8,
}

pub fn stm32_internal_flash_calculate_sha256(a: &Stm32FlashSha256Args) -> TcmdResult<FlashSha256> {
    use core::fmt::Write;
    let bank = internal_flash::bank_of_range(a.address, a.length);
    let data = internal_flash::read(a.address, a.length).filter(|_| bank != 0);
    let data = data.ok_or_else(|| {
        tcmd_err!(
            9,
            "Error: Address range spans multiple banks or is out of range"
        )
    })?;
    let mut sha256 = heapless::String::new();
    let _ = write!(sha256, "{}", Hex(&crypto::sha256(data)));
    Ok(FlashSha256 {
        sha256,
        offset: a.address,
        length: a.length,
        bank,
    })
}
