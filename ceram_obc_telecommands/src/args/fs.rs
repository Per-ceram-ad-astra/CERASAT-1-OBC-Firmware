use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashChipArgs {
    pub chip_num: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashReadHexArgs {
    pub chip_num: u8,
    pub page_num: u32,
    /// 1 to 2048.
    pub num_bytes: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashWriteHexArgs<'a> {
    pub chip_num: u8,
    pub page_num: u32,
    /// Hex bytes (spaces/underscores allowed), up to one page.
    pub data_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashEraseArgs {
    pub chip_num: u8,
    /// Any page in the block to erase.
    pub page_num: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashBenchmarkArgs {
    pub chip_num: u8,
    pub page_num: u32,
    /// Up to 2048.
    pub test_data_length: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsPathArgs<'a> {
    pub path: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsListDirectoryArgs<'a> {
    pub path: &'a str,
    /// Number of entries to skip.
    #[serde(default)]
    pub offset: u16,
    /// Max entries to list (0 = all).
    #[serde(default)]
    pub count: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsWriteFileStrArgs<'a> {
    pub path: &'a str,
    pub content: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsWriteFileHexArgs<'a> {
    pub path: &'a str,
    pub offset: u32,
    pub data_hex: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsReadFileArgs<'a> {
    pub path: &'a str,
    #[serde(default)]
    pub offset: u32,
    /// Max bytes (0 = as much as fits / whole file for hashing).
    #[serde(default)]
    pub length: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsDemoWriteRandomDataArgs<'a> {
    pub path: &'a str,
    pub file_size: u32,
    /// 0 = constant byte, 255 = fully random, else bytes are random % this value.
    pub randomness_amount: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsBenchmarkArgs {
    pub write_chunk_size: u16,
    pub write_chunk_count: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsCompressArgs<'a> {
    pub src_path: &'a str,
    pub dest_path: &'a str,
    /// 4 to 12.
    pub window_sz2: u8,
    /// 3 to window_sz2 - 1.
    pub lookahead_sz2: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsSearchArgs<'a> {
    pub path: &'a str,
    /// Text (for `*_str_*`) or hex bytes (for `*_hex_*`) to search for.
    pub needle: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsFindNthArgs<'a> {
    pub path: &'a str,
    pub needle: &'a str,
    /// 1-based occurrence number.
    pub n: u16,
}
