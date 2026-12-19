//! STM32L4R5 internal flash (2 MiB, dual-bank: 256 x 4 KiB pages per bank).
//! Port of `stm32/stm32_internal_flash_drivers.c`, at register level (what the HAL does).

use core::ptr::write_volatile;

use embassy_stm32::pac::FLASH;

pub const BANK_1_ADDRESS: u32 = 0x0800_0000;
pub const BANK_2_ADDRESS: u32 = 0x0810_0000;
/// Exclusive end of bank 2.
pub const FLASH_END: u32 = 0x0820_0000;
pub const PAGE_SIZE: usize = 4096;
pub const PAGES_PER_BANK: u16 = 256;

/// SR: OPERR, PROGERR, WRPERR, PGAERR, SIZERR, PGSERR, MISERR, FASTERR, RDERR, OPTVERR.
const SR_ERRORS: u32 = 0xC3FA;

/// C: `STM32_internal_flash_write_return_t`.
#[derive(Clone, Copy, Debug)]
pub enum WriteError {
    AddressTooLow = 1,
    OverlapsBothBanks = 2,
    AddressTooHigh = 3,
    OperationFailed = 6,
}

impl WriteError {
    pub fn message(self) -> &'static str {
        match self {
            Self::AddressTooLow => "Error: Address too low for internal flash write.",
            Self::OverlapsBothBanks => {
                "Error: Write address overlaps both flash banks, which is not allowed."
            }
            Self::AddressTooHigh => "Error: Write exceeds internal flash memory bounds.",
            Self::OperationFailed => "Error: Internal flash write operation failed.",
        }
    }
}

fn unlock() {
    if FLASH.cr().read().lock() {
        FLASH.keyr().write_value(0x4567_0123);
        FLASH.keyr().write_value(0xCDEF_89AB);
    }
}

fn lock() {
    FLASH.cr().modify(|w| w.set_lock(true));
}

/// Writing back the read value clears the write-1-to-clear error flags.
fn clear_errors() {
    FLASH.sr().modify(|_| {});
}

fn wait_ready() -> Result<(), u32> {
    while FLASH.sr().read().bsy() {}
    let errors = FLASH.sr().read().0 & SR_ERRORS;
    clear_errors();
    if errors == 0 { Ok(()) } else { Err(errors) }
}

/// Run `f` with flash unlocked and interrupts off (the CPU stalls on flash reads during an operation anyway).
fn unlocked<R>(f: impl FnOnce() -> R) -> R {
    cortex_m::interrupt::free(|_| {
        clear_errors();
        unlock();
        let r = f();
        lock();
        r
    })
}

/// C: `STM32_internal_flash_write()`. Pads the last double-word with 0xFF.
pub fn write(address: u32, data: &[u8]) -> Result<(), WriteError> {
    let end = address + data.len() as u32;
    if address < BANK_1_ADDRESS {
        return Err(WriteError::AddressTooLow);
    }
    if address < BANK_2_ADDRESS && end > BANK_2_ADDRESS {
        return Err(WriteError::OverlapsBothBanks);
    }
    if end > FLASH_END {
        return Err(WriteError::AddressTooHigh);
    }
    unlocked(|| {
        for (i, chunk) in data.chunks(8).enumerate() {
            let mut dw = [0xFFu8; 8];
            dw[..chunk.len()].copy_from_slice(chunk);
            let addr = address + 8 * i as u32;
            FLASH.cr().modify(|w| w.set_pg(true));
            // SAFETY: address range checked above; flash is unlocked and PG is set.
            unsafe {
                write_volatile(
                    addr as *mut u32,
                    u32::from_le_bytes([dw[0], dw[1], dw[2], dw[3]]),
                );
                write_volatile(
                    (addr + 4) as *mut u32,
                    u32::from_le_bytes([dw[4], dw[5], dw[6], dw[7]]),
                );
            }
            let r = wait_ready();
            FLASH.cr().modify(|w| w.set_pg(false));
            r.map_err(|_| WriteError::OperationFailed)?;
        }
        Ok(())
    })
}

/// C: `STM32_internal_flash_read()` without the copy: the flash is memory-mapped.
pub fn read(address: u32, len: u32) -> Option<&'static [u8]> {
    if address < BANK_1_ADDRESS || address.checked_add(len)? > FLASH_END {
        return None;
    }
    // SAFETY: inside the memory-mapped internal flash.
    Some(unsafe { core::slice::from_raw_parts(address as *const u8, len as usize) })
}

/// C: `STM32_internal_flash_page_erase()`. Bank 2 pages are numbered 256..=511, as in C.
pub fn page_erase(bank: u8, start_page: u16, count: u16) -> Result<(), u8> {
    let (first, last) = match bank {
        1 => (0, PAGES_PER_BANK - 1),
        2 => (PAGES_PER_BANK, 2 * PAGES_PER_BANK - 1),
        _ => return Err(1),
    };
    if !(first..=last).contains(&start_page) {
        return Err(bank + 1);
    }
    if !(1..=PAGES_PER_BANK).contains(&count) {
        return Err(4);
    }
    if start_page + count - 1 > last {
        return Err(5);
    }
    unlocked(|| {
        for page in start_page..start_page + count {
            FLASH.cr().modify(|w| {
                w.set_per(true);
                w.set_pnb(page as u8); // HAL masks to the in-bank page number too.
                w.set_bker(bank == 2);
                w.set_start(true);
            });
            let r = wait_ready();
            FLASH.cr().modify(|w| w.set_per(false));
            r.map_err(|_| 8u8)?;
        }
        Ok(())
    })
}

/// C: `STM32_internal_flash_get_active_flash_bank()`: 1, or 2 when booting from bank 2.
pub fn active_bank() -> u8 {
    u8::from(FLASH.optr().read().bfb()) + 1
}

/// C: `STM32_internal_flash_bank_erase()`. Refuses the active bank.
pub fn bank_erase(bank: u8) -> Result<(), u8> {
    if bank == active_bank() {
        return Err(1);
    }
    if bank != 1 && bank != 2 {
        return Err(2);
    }
    unlocked(|| {
        FLASH.cr().modify(|w| {
            w.set_mer(usize::from(bank - 1), true);
            w.set_start(true);
        });
        let r = wait_ready();
        FLASH
            .cr()
            .modify(|w| w.set_mer(usize::from(bank - 1), false));
        r.map_err(|_| 5u8)
    })
}

/// C: `STM32_internal_flash_set_active_flash_bank()`. Reloading the option bytes resets the MCU.
pub fn set_active_bank(bank: u8) -> Result<(), u8> {
    if bank != 1 && bank != 2 {
        return Err(1);
    }
    if bank == active_bank() {
        return Err(2);
    }
    unlocked(|| {
        FLASH.optkeyr().write_value(0x0819_2A3B);
        FLASH.optkeyr().write_value(0x4C5D_6E7F);
        FLASH.optr().modify(|w| w.set_bfb(bank == 2));
        FLASH.cr().modify(|w| w.set_optstrt(true));
        wait_ready().map_err(|_| 30u8)?;
        FLASH.cr().modify(|w| w.set_obl_launch(true)); // Does not return.
        Ok(())
    })
}

/// Raw option-byte registers (C returned the HAL's decoded `FLASH_OBProgramInitTypeDef`).
#[derive(serde::Serialize)]
pub struct OptionBytes {
    pub optr: u32,
    pub wrp1ar: u32,
    pub wrp1br: u32,
    pub wrp2ar: u32,
    pub wrp2br: u32,
    pub pcrop1sr: u32,
    pub pcrop1er: u32,
    pub rdp_level: u8,
    pub active_bank: u8,
}

pub fn option_bytes() -> OptionBytes {
    let optr = FLASH.optr().read();
    OptionBytes {
        optr: optr.0,
        wrp1ar: FLASH.wrp1ar().read().0,
        wrp1br: FLASH.wrp1br().read().0,
        wrp2ar: FLASH.wrp2ar().read().0,
        wrp2br: FLASH.wrp2br().read().0,
        pcrop1sr: FLASH.pcrop1sr().read().0,
        pcrop1er: FLASH.pcrop1er().read().0,
        rdp_level: optr.rdp(),
        active_bank: active_bank(),
    }
}

/// C: `STM32_internal_flash_what_bank_is_this_address()`: 0 if out of range or spanning both banks.
pub fn bank_of_range(address: u32, len: u32) -> u8 {
    let Some(end) = address.checked_add(len) else {
        return 0;
    };
    if len == 0 {
        0
    } else if address >= BANK_1_ADDRESS && end <= BANK_2_ADDRESS {
        1
    } else if address >= BANK_2_ADDRESS && end <= FLASH_END {
        2
    } else {
        0
    }
}
