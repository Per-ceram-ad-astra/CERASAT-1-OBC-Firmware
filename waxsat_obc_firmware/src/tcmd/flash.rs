//! Flash telecommands. Port of `telecommands/flash_telecommand_defs.c` and `flash_benchmark.c`.

use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_telecommands::args::fs::*;
use core::fmt::Write;
use embassy_time::Instant;
use serde::Serialize;

use super::{Hex, Message, OwnedMessage, Response, TcmdResult, parse_hex, respond};
use crate::flash::{
    self, FLASH_CHIP_PAGE_SIZE_BYTES, FLASH_CHIP_PAGES_PER_BLOCK, FLASH_CHIP_SIZE_BYTES,
    PhysicalAddress, VALID_CHIP_NUMBERS,
};
use crate::{fs, tcmd_err};

const PAGE: usize = FLASH_CHIP_PAGE_SIZE_BYTES as usize;
const PAGE_COUNT: u32 = FLASH_CHIP_SIZE_BYTES / FLASH_CHIP_PAGE_SIZE_BYTES;

fn check_chip(chip: u8) -> TcmdResult<()> {
    if VALID_CHIP_NUMBERS.contains(&chip) {
        Ok(())
    } else {
        Err(tcmd_err!(
            2,
            "Chip number is out of range. Must be one of {:?}.",
            VALID_CHIP_NUMBERS
        ))
    }
}

fn check_page(page: u32) -> TcmdResult<PhysicalAddress> {
    if page >= PAGE_COUNT {
        return Err(tcmd_err!(
            3,
            "Page number is out of range. Must be 0 to {}.",
            PAGE_COUNT - 1
        ));
    }
    Ok(PhysicalAddress { row: page, col: 0 })
}

pub fn flash_activate_each_cs() -> TcmdResult<Message<'static>> {
    for chip in VALID_CHIP_NUMBERS {
        log_message!(
            LogSystem::Obc,
            LogSeverity::Normal,
            LogSink::ALL,
            "Activating CS: {}",
            chip
        );
        let _ = flash::with(|f| f.enable_then_disable_chip_select(chip));
        crate::watchdog::pet_if_due();
    }
    Ok(Message {
        message: "All CS activated and deactivated.",
    })
}

#[derive(Serialize)]
pub struct Reachability {
    /// Chip number -> error (null if reachable).
    chips: heapless::Vec<(u8, Option<flash::FlashError>), 6>,
    unreachable_count: u8,
}

pub fn flash_each_is_reachable() -> TcmdResult<Reachability> {
    let mut r = Reachability {
        chips: heapless::Vec::new(),
        unreachable_count: 0,
    };
    for chip in VALID_CHIP_NUMBERS {
        let e = flash::with(|f| f.is_reachable(chip)).err();
        r.unreachable_count += u8::from(e.is_some());
        let _ = r.chips.push((chip, e));
    }
    if r.unreachable_count > 0 {
        return Err(tcmd_err!(
            1,
            "{}/{} chips are not reachable: {:?}",
            r.unreachable_count,
            VALID_CHIP_NUMBERS.len(),
            r.chips.as_slice()
        ));
    }
    Ok(r)
}

pub fn flash_read_hex(a: &FlashReadHexArgs, out: &mut Response) -> u8 {
    #[derive(Serialize)]
    struct PageHex<'a> {
        data_hex: Hex<'a>,
    }
    let mut buf = [0u8; PAGE];
    let r = (|| {
        check_chip(a.chip_num)?;
        let addr = check_page(a.page_num)?;
        let n = usize::from(a.num_bytes);
        if n == 0 || n > PAGE {
            return Err(tcmd_err!(
                3,
                "Invalid number of bytes to read: {}. Must be 1 to {}.",
                n,
                PAGE
            ));
        }
        flash::with(|f| f.read_page(a.chip_num, addr, &mut buf[..n]))
            .map_err(|e| tcmd_err!(4, "Error reading flash: {:?}", e))?;
        Ok(n)
    })();
    respond(
        out,
        r.map(|n| PageHex {
            data_hex: Hex(&buf[..n]),
        }),
    )
}

pub fn flash_write_hex(a: &FlashWriteHexArgs<'_>) -> TcmdResult<OwnedMessage> {
    let mut buf = [0u8; PAGE];
    let data = parse_hex(a.data_hex, &mut buf)?;
    check_chip(a.chip_num)?;
    let addr = check_page(a.page_num)?;
    flash::with(|f| f.program_page(a.chip_num, addr, data))
        .map_err(|e| tcmd_err!(4, "Error writing flash: {:?}", e))?;
    Ok(OwnedMessage::new(format_args!(
        "Wrote {} bytes to flash at page number {} on chip {}.",
        data.len(),
        a.page_num,
        a.chip_num
    )))
}

pub fn flash_erase(a: &FlashEraseArgs) -> TcmdResult<OwnedMessage> {
    check_chip(a.chip_num)?;
    let addr = check_page(a.page_num)?;
    flash::with(|f| f.erase_block(a.chip_num, addr))
        .map_err(|e| tcmd_err!(4, "Error erasing flash: {:?}", e))?;
    Ok(OwnedMessage::new(format_args!(
        "Successfully erased block containing page number {} on chip {}.",
        a.page_num, a.chip_num
    )))
}

#[derive(Serialize)]
pub struct FlashBenchmark {
    erase_ms: u64,
    write_ms: u64,
    read_ms: u64,
}

/// C: `FLASH_benchmark_erase_write_read()`. Erases the block holding `page_num`, writes a pattern,
/// reads and verifies it.
pub fn flash_benchmark_erase_write_read(a: &FlashBenchmarkArgs) -> TcmdResult<FlashBenchmark> {
    check_chip(a.chip_num)?;
    let addr = check_page(a.page_num)?;
    let len = usize::from(a.test_data_length);
    if len > PAGE {
        return Err(tcmd_err!(5, "test_data_length must be <= {} bytes", PAGE));
    }
    let mut write = [0u8; PAGE];
    for (i, b) in write.iter_mut().enumerate() {
        *b = ((i + 42) % 256) as u8;
    }
    let t = Instant::now();
    flash::with(|f| f.erase_block(a.chip_num, addr))
        .map_err(|e| tcmd_err!(1, "Erase failed: {:?}", e))?;
    let erase_ms = t.elapsed().as_millis();
    let t = Instant::now();
    flash::with(|f| f.program_page(a.chip_num, addr, &write[..len]))
        .map_err(|e| tcmd_err!(2, "Write failed: {:?}", e))?;
    let write_ms = t.elapsed().as_millis();
    let mut read = [0u8; PAGE];
    let t = Instant::now();
    flash::with(|f| f.read_page(a.chip_num, addr, &mut read[..len]))
        .map_err(|e| tcmd_err!(3, "Read failed: {:?}", e))?;
    let read_ms = t.elapsed().as_millis();
    if let Some(i) = (0..len).find(|&i| read[i] != write[i]) {
        return Err(tcmd_err!(
            4,
            "Verify failed at index {}. Expected {}, got {}.",
            i,
            write[i],
            read[i]
        ));
    }
    Ok(FlashBenchmark {
        erase_ms,
        write_ms,
        read_ms,
    })
}

pub fn flash_reset(a: &FlashChipArgs) -> TcmdResult<OwnedMessage> {
    check_chip(a.chip_num)?;
    flash::with(|f| f.reset(a.chip_num))
        .map_err(|e| tcmd_err!(2, "Error resetting flash chip: {:?}", e))?;
    Ok(OwnedMessage::new(format_args!(
        "Successfully reset chip {}.",
        a.chip_num
    )))
}

#[derive(Serialize)]
pub struct StatusRegister {
    status_register: heapless::String<4>,
}

pub fn flash_read_status_register(a: &FlashChipArgs) -> TcmdResult<StatusRegister> {
    check_chip(a.chip_num)?;
    let v = flash::with(|f| f.read_status_register(a.chip_num))
        .map_err(|e| tcmd_err!(2, "Error reading status register: {:?}", e))?;
    let mut status_register = heapless::String::new();
    let _ = write!(status_register, "0x{v:02X}");
    Ok(StatusRegister { status_register })
}

pub fn flash_force_corrupt_filesystem(a: &FlashChipArgs) -> TcmdResult<OwnedMessage> {
    check_chip(a.chip_num)?;
    if let Err(e) = fs::ensure_unmounted() {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Warning,
            LogSink::all_except(LogSink::FILE),
            "Error unmounting LittleFS before format. LFS_ensure_unmounted() -> {}. Steamrolling.",
            e
        );
    }
    const NUM_BLOCKS_TO_CORRUPT: u32 = 4 * 64;
    for block in 0..NUM_BLOCKS_TO_CORRUPT {
        // The C passed the block number as a page number (so only erased 4 blocks); this erases
        // the 256 leading blocks its message claims.
        flash::with(|f| {
            f.erase_block(
                a.chip_num,
                PhysicalAddress {
                    row: block * FLASH_CHIP_PAGES_PER_BLOCK,
                    col: 0,
                },
            )
        })
        .map_err(|e| {
            tcmd_err!(
                3,
                "Error erasing block {} on chip {}: FLASH error {:?}",
                block,
                a.chip_num,
                e
            )
        })?;
        crate::watchdog::pet_if_due();
    }
    Ok(OwnedMessage::new(format_args!(
        "Successfully corrupted filesystem on chip {} (erased {} leading blocks)! You may want to re-format before rebooting, if access to the satellite is challenging.",
        a.chip_num, NUM_BLOCKS_TO_CORRUPT
    )))
}
