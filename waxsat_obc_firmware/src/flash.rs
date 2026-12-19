//! Driver for the MT29F1G 1Gib (128 MiB) SPI NAND flash chips on SPI1.
//!
//! Port of `littlefs/flash_driver.c` and `littlefs/flash_internal_spi.c`.

use embassy_stm32::gpio::Output;
use embassy_stm32::mode::Blocking;
use embassy_stm32::spi::Spi;
use embassy_time::{Duration, Instant};
use serde::Serialize;

use waxsat_obc_logic::littlefs::BlockDevice;

use crate::shared::Shared;

pub const FLASH_CHIP_PAGE_SIZE_BYTES: u32 = 2048;
pub const FLASH_CHIP_PAGES_PER_BLOCK: u32 = 64;
pub const FLASH_CHIP_BLOCK_SIZE_BYTES: u32 =
    FLASH_CHIP_PAGE_SIZE_BYTES * FLASH_CHIP_PAGES_PER_BLOCK;
pub const FLASH_CHIP_SIZE_BYTES: u32 = 134_217_728;
/// Chip-select numbers 0-3 are flash chips; 8-9 are FRAM (unused).
pub const VALID_CHIP_NUMBERS: [u8; 6] = [0, 1, 2, 3, 8, 9];

const CMD_PAGE_READ: u8 = 0x13;
const CMD_READ_FROM_CACHE: u8 = 0x03;
const CMD_PROGRAM_LOAD: u8 = 0x02;
const CMD_PROGRAM_EXECUTE: u8 = 0x10;
const CMD_BLOCK_ERASE: u8 = 0xD8;
const CMD_WRITE_ENABLE: u8 = 0x06;
const CMD_WRITE_DISABLE: u8 = 0x04;
const CMD_GET_FEATURES: u8 = 0x0F;
const CMD_SET_FEATURES: u8 = 0x1F;
const CMD_READ_ID: u8 = 0x9F;
const CMD_RESET: u8 = 0xFF;

const FEAT_BLOCK_LOCK: u8 = 0xA0;
const FEAT_STATUS: u8 = 0xC0;
const STATUS_OP_IN_PROGRESS: u8 = 1 << 0;

/// Max time to wait for an operation. Datasheet max block erase is 10 ms.
/// (The C driver polled 20 times instead, which relied on HAL call overhead for its timing.)
const BUSY_TIMEOUT: Duration = Duration::from_millis(50);

/// C: `FLASH_error_enum_t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(i8)]
pub enum FlashError {
    SpiTransmitFailed = -3,
    SpiReceiveFailed = -4,
    DeviceBusyTimeout = -6,
    Unknown = -7,
    InvalidChipNumber = -9,
}

/// A page-granular physical address.
#[derive(Clone, Copy, Debug)]
pub struct PhysicalAddress {
    /// Page number (not bytes).
    pub row: u32,
    /// Byte within the page (0..2047).
    pub col: u32,
}

impl PhysicalAddress {
    /// LittleFS block + offset to a physical address.
    pub const fn from_block_offset(block: u32, offset: u32) -> Self {
        Self {
            row: block * FLASH_CHIP_PAGES_PER_BLOCK + offset / FLASH_CHIP_PAGE_SIZE_BYTES,
            col: offset % FLASH_CHIP_PAGE_SIZE_BYTES,
        }
    }
    /// Byte address within a chip to a physical address.
    pub const fn from_byte_address(addr: u32) -> Self {
        Self {
            row: addr / FLASH_CHIP_PAGE_SIZE_BYTES,
            col: addr % FLASH_CHIP_PAGE_SIZE_BYTES,
        }
    }
}

pub struct NandFlash {
    pub spi: Spi<'static, Blocking, embassy_stm32::spi::mode::Master>,
    /// CS pins in the order of `VALID_CHIP_NUMBERS`.
    pub cs: [Output<'static>; 6],
}

pub static FLASH: Shared<NandFlash> = Shared::uninit();

const fn row_bytes(row: u32) -> [u8; 3] {
    let b = row.to_be_bytes();
    [b[1], b[2], b[3]]
}

impl NandFlash {
    fn cs_index(chip: u8) -> Result<usize, FlashError> {
        VALID_CHIP_NUMBERS
            .iter()
            .position(|&c| c == chip)
            .ok_or(FlashError::InvalidChipNumber)
    }

    fn all_cs_high(&mut self) {
        for cs in &mut self.cs {
            cs.set_high();
        }
    }

    /// Select `chip`, run `f`, deselect. The select must come after all others are deselected.
    fn transaction<R>(
        &mut self,
        chip: u8,
        f: impl FnOnce(&mut Spi<'static, Blocking, embassy_stm32::spi::mode::Master>) -> R,
    ) -> Result<R, FlashError> {
        let idx = Self::cs_index(chip)?;
        self.all_cs_high();
        self.cs[idx].set_low();
        let r = f(&mut self.spi);
        self.all_cs_high();
        Ok(r)
    }

    fn send_command(&mut self, chip: u8, cmd: &[u8]) -> Result<(), FlashError> {
        self.transaction(chip, |spi| spi.blocking_write(cmd))?
            .map_err(|_| FlashError::SpiTransmitFailed)
    }

    fn send_command_with_data(
        &mut self,
        chip: u8,
        cmd: &[u8],
        data: &[u8],
    ) -> Result<(), FlashError> {
        self.transaction(chip, |spi| {
            spi.blocking_write(cmd)
                .and_then(|()| spi.blocking_write(data))
        })?
        .map_err(|_| FlashError::SpiTransmitFailed)
    }

    fn send_command_receive_response(
        &mut self,
        chip: u8,
        cmd: &[u8],
        response: &mut [u8],
    ) -> Result<(), FlashError> {
        self.transaction(chip, |spi| {
            spi.blocking_write(cmd)
                .map_err(|_| FlashError::SpiTransmitFailed)?;
            spi.blocking_read(response)
                .map_err(|_| FlashError::SpiReceiveFailed)
        })?
    }

    /// C: `FLASH_init()`: disable the power-on block lock.
    pub fn init(&mut self, chip: u8) -> Result<(), FlashError> {
        self.send_command(chip, &[CMD_SET_FEATURES, FEAT_BLOCK_LOCK, 0x00])
    }

    pub fn read_status_register(&mut self, chip: u8) -> Result<u8, FlashError> {
        let mut r = [0u8; 1];
        self.send_command_receive_response(chip, &[CMD_GET_FEATURES, FEAT_STATUS], &mut r)?;
        Ok(r[0])
    }

    fn wait_until_ready(&mut self, chip: u8) -> Result<(), FlashError> {
        let start = Instant::now();
        loop {
            if self.read_status_register(chip)? & STATUS_OP_IN_PROGRESS == 0 {
                return Ok(());
            }
            if start.elapsed() > BUSY_TIMEOUT {
                return Err(FlashError::DeviceBusyTimeout);
            }
        }
    }

    fn write_enable(&mut self, chip: u8) -> Result<(), FlashError> {
        self.send_command(chip, &[CMD_WRITE_ENABLE])
    }

    fn write_disable(&mut self, chip: u8) -> Result<(), FlashError> {
        self.send_command(chip, &[CMD_WRITE_DISABLE])
    }

    pub fn erase_block(&mut self, chip: u8, addr: PhysicalAddress) -> Result<(), FlashError> {
        let _ = self.write_enable(chip);
        let r = row_bytes(addr.row);
        let result = self
            .send_command(chip, &[CMD_BLOCK_ERASE, r[0], r[1], r[2]])
            .and_then(|()| self.wait_until_ready(chip));
        let _ = self.write_disable(chip);
        result
    }

    pub fn program_page(
        &mut self,
        chip: u8,
        addr: PhysicalAddress,
        data: &[u8],
    ) -> Result<(), FlashError> {
        let _ = self.write_enable(chip);
        #[allow(clippy::cast_possible_truncation)]
        let col = (addr.col as u16).to_be_bytes();
        let r = row_bytes(addr.row);
        let result = self
            .send_command_with_data(chip, &[CMD_PROGRAM_LOAD, col[0], col[1]], data)
            .and_then(|()| self.send_command(chip, &[CMD_PROGRAM_EXECUTE, r[0], r[1], r[2]]))
            .and_then(|()| self.wait_until_ready(chip));
        let _ = self.write_disable(chip);
        result
    }

    pub fn read_page(
        &mut self,
        chip: u8,
        addr: PhysicalAddress,
        buf: &mut [u8],
    ) -> Result<(), FlashError> {
        let r = row_bytes(addr.row);
        self.send_command(chip, &[CMD_PAGE_READ, r[0], r[1], r[2]])?;
        self.wait_until_ready(chip)?;
        #[allow(clippy::cast_possible_truncation)]
        let col = (addr.col as u16).to_be_bytes();
        // One dummy byte after the column address (datasheet p. 18).
        self.send_command_receive_response(chip, &[CMD_READ_FROM_CACHE, col[0], col[1], 0x00], buf)
    }

    /// Reads the ID; expects Micron 0x2C 0x14.
    pub fn is_reachable(&mut self, chip: u8) -> Result<(), FlashError> {
        let mut id = [0u8; 2];
        self.send_command_receive_response(chip, &[CMD_READ_ID, 0x00], &mut id)?;
        if id == [0x2C, 0x14] {
            Ok(())
        } else {
            Err(FlashError::Unknown)
        }
    }

    pub fn reset(&mut self, chip: u8) -> Result<(), FlashError> {
        self.send_command(chip, &[CMD_RESET])
    }

    /// For testing: hold the chip select low for one second.
    pub fn enable_then_disable_chip_select(&mut self, chip: u8) -> Result<(), FlashError> {
        self.transaction(chip, |_| embassy_time::block_for(Duration::from_secs(1)))
    }
}

/// Run `f` on the flash driver. Fails with `Unknown` if it is busy (re-entrant use).
pub fn with<R>(f: impl FnOnce(&mut NandFlash) -> Result<R, FlashError>) -> Result<R, FlashError> {
    FLASH.try_with(f).unwrap_or(Err(FlashError::Unknown))
}

/// LittleFS block device on flash chip 0 (C: `littlefs_driver.c`).
pub struct FlashBlockDevice;

const LFS_CHIP_NUMBER: u8 = 0;

impl BlockDevice for FlashBlockDevice {
    fn read(&mut self, block: u32, off: u32, buf: &mut [u8]) -> Result<(), i32> {
        with(|f| {
            f.read_page(
                LFS_CHIP_NUMBER,
                PhysicalAddress::from_block_offset(block, off),
                buf,
            )
        })
        .map_err(|e| i32::from(e as i8))
    }
    fn prog(&mut self, block: u32, off: u32, data: &[u8]) -> Result<(), i32> {
        with(|f| {
            f.program_page(
                LFS_CHIP_NUMBER,
                PhysicalAddress::from_block_offset(block, off),
                data,
            )
        })
        .map_err(|e| i32::from(e as i8))
    }
    fn erase(&mut self, block: u32) -> Result<(), i32> {
        with(|f| {
            f.erase_block(
                LFS_CHIP_NUMBER,
                PhysicalAddress::from_block_offset(block, 0),
            )
        })
        .map_err(|e| i32::from(e as i8))
    }
}
