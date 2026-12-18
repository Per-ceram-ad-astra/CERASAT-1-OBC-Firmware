//! STM32 internal flash and task-introspection telecommand arguments.

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stm32FlashReadArgs {
    pub address: u32,
    /// At most 2048 (response size).
    pub num_bytes: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stm32FlashWriteArgs<'a> {
    pub address: u32,
    /// At most 4096 bytes.
    pub data_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stm32FlashPageEraseArgs {
    /// 1 or 2.
    pub bank: u8,
    /// Bank 1: 0..=255. Bank 2: 256..=511.
    pub start_page: u16,
    pub num_pages: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stm32FlashBankArgs {
    /// 1 or 2.
    pub bank: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stm32FlashWriteFileArgs<'a> {
    pub file_path: &'a str,
    /// At most 4096.
    pub num_bytes: u32,
    pub file_offset: u32,
    pub address: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stm32FlashSha256Args {
    pub address: u32,
    pub length: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoStackUsageArgs {
    /// At most 1_000_000.
    pub num_bytes: u32,
}
