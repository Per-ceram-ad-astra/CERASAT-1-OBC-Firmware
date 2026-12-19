//! Filesystem telecommands. Port of `telecommands/lfs_telecommand_defs.c`,
//! `lfs_search_telecommand_defs.c` and the LittleFS helpers they call.

use waxsat_obc_logic::heatshrink::{self, BitState, Encoder};
use waxsat_obc_logic::littlefs::{DirEntry, EntryType, FsInfo, LfsError, LittleFs, OpenFlags};
use waxsat_obc_logic::log::{LogSeverity, LogSink, LogSystem};
use waxsat_obc_logic::log_message;
use waxsat_obc_logic::search::Matcher;
use waxsat_obc_telecommands::args::fs::*;
use embassy_time::Instant;
use serde::Serialize;
use serde::ser::SerializeMap;
use sha2::Digest;

use super::{Hex, Message, OwnedMessage, Response, TcmdResult, parse_hex, respond};
use crate::shared::Shared;
use crate::{fs, tcmd_err, watchdog};

fn lfs<R>(
    code: u8,
    what: &str,
    f: impl FnOnce(&mut LittleFs) -> Result<R, LfsError>,
) -> TcmdResult<R> {
    fs::with(f).map_err(|e| tcmd_err!(code, "Error: {} -> {}", what, e))
}

pub fn fs_format_storage() -> TcmdResult<Message<'static>> {
    if let Err(e) = fs::ensure_unmounted() {
        log_message!(
            LogSystem::Lfs,
            LogSeverity::Warning,
            LogSink::all_except(LogSink::FILE),
            "Error unmounting LittleFS before format. LFS_ensure_unmounted() -> {}. Steamrolling.",
            e
        );
    }
    lfs(1, "LFS_format()", LittleFs::format)?;
    Ok(Message {
        message: "LittleFS successfully formatted",
    })
}

pub fn fs_mount() -> TcmdResult<Message<'static>> {
    fs::mount_logged().map_err(|e| tcmd_err!(1, "Error: LFS_mount() -> {}", e))?;
    Ok(Message {
        message: "LittleFS successfully mounted",
    })
}

pub fn fs_unmount() -> TcmdResult<Message<'static>> {
    fs::flush_log_buffer();
    lfs(1, "LFS_unmount()", LittleFs::unmount)?;
    Ok(Message {
        message: "LittleFS successfully unmounted",
    })
}

/// Visit entries `offset..offset+count` (count 0 = all) of a directory.
fn for_each_entry(a: &FsListDirectoryArgs<'_>, mut f: impl FnMut(&DirEntry)) -> TcmdResult<()> {
    let (mut skip, mut left) = (a.offset, if a.count == 0 { u16::MAX } else { a.count });
    lfs(1, "LittleFS List Directory", |fs| {
        fs.ensure_mounted()?;
        fs.list_dir(a.path, |e| {
            if skip > 0 {
                skip -= 1;
                return true;
            }
            if left == 0 {
                return false;
            }
            left -= 1;
            f(e);
            true
        })
    })
}

/// Logs the listing, like the C (which only logged it).
pub fn fs_list_directory(a: &FsListDirectoryArgs<'_>) -> TcmdResult<OwnedMessage> {
    log_message!(
        LogSystem::Lfs,
        LogSeverity::Normal,
        LogSink::all_except(LogSink::FILE),
        "Name (Bytes)"
    );
    for_each_entry(a, |e| match e.entry_type {
        EntryType::File => log_message!(
            LogSystem::Lfs,
            LogSeverity::Normal,
            LogSink::all_except(LogSink::FILE),
            "{} ({} B)",
            e.name,
            e.size
        ),
        EntryType::Dir => log_message!(
            LogSystem::Lfs,
            LogSeverity::Normal,
            LogSink::all_except(LogSink::FILE),
            "{}/",
            e.name
        ),
    })?;
    Ok(OwnedMessage::new(format_args!(
        "Successfully listed contents from directory: {}",
        a.path
    )))
}

const MAX_JSON_LISTING: usize = 64;

/// `{"/dir/file": size, "/dir/subdir/": null, ...}` (C: `LFS_list_directory_json_dict`).
pub struct Listing<'a> {
    root: &'a str,
    entries: heapless::Vec<DirEntry, MAX_JSON_LISTING>,
}

impl Serialize for Listing<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use core::fmt::Write;
        let root = self.root.trim_end_matches('/').trim_start_matches('/');
        let mut m = s.serialize_map(Some(self.entries.len()))?;
        for e in &self.entries {
            let mut key: heapless::String<{ 3 * waxsat_obc_logic::littlefs::LFS_MAX_PATH_LENGTH }> =
                heapless::String::new();
            let _ = if root.is_empty() {
                write!(key, "/{}", e.name)
            } else {
                write!(key, "/{}/{}", root, e.name)
            };
            match e.entry_type {
                EntryType::File => m.serialize_entry(key.as_str(), &e.size)?,
                EntryType::Dir => {
                    let _ = key.push('/');
                    m.serialize_entry(key.as_str(), &())?;
                }
            }
        }
        m.end()
    }
}

pub fn fs_list_directory_json<'a>(a: &FsListDirectoryArgs<'a>) -> TcmdResult<Listing<'a>> {
    let mut l = Listing {
        root: a.path,
        entries: heapless::Vec::new(),
    };
    let mut overflow = false;
    for_each_entry(a, |e| overflow |= l.entries.push(e.clone()).is_err())?;
    if overflow {
        return Err(tcmd_err!(
            2,
            "More than {} entries; use offset/count.",
            MAX_JSON_LISTING
        ));
    }
    Ok(l)
}

pub fn fs_make_directory(a: &FsPathArgs<'_>) -> TcmdResult<Message<'static>> {
    match fs::with(|fs| fs.make_dir(a.path)) {
        Ok(()) => Ok(Message {
            message: "Directory successfully created",
        }),
        Err(LfsError::EXIST) => Err(tcmd_err!(1, "Directory already exists")),
        Err(e) => Err(tcmd_err!(1, "Error: LFS_make_directory() -> {}", e)),
    }
}

pub fn fs_write_file_str(a: &FsWriteFileStrArgs<'_>) -> TcmdResult<Message<'static>> {
    lfs(1, "LFS_write_file()", |fs| {
        fs.write_file(a.path, a.content.as_bytes())
    })?;
    Ok(Message {
        message: "LittleFS write successful!",
    })
}

pub fn fs_write_file_hex(a: &FsWriteFileHexArgs<'_>) -> TcmdResult<OwnedMessage> {
    let mut buf = [0u8; 2048];
    let data = parse_hex(a.data_hex, &mut buf)?;
    lfs(1, "LittleFS Writing", |fs| {
        fs.write_file_with_offset(a.path, a.offset, data)
    })?;
    Ok(OwnedMessage::new(format_args!(
        "LittleFS Successfully Wrote {} bytes of hex data!",
        data.len()
    )))
}

pub fn fs_delete_file(a: &FsPathArgs<'_>) -> TcmdResult<Message<'static>> {
    lfs(1, "LFS_delete_file()", |fs| fs.remove(a.path))?;
    Ok(Message {
        message: "LittleFS successfully deleted file!",
    })
}

pub fn fs_delete_dir(a: &FsPathArgs<'_>) -> TcmdResult<Message<'static>> {
    lfs(1, "LFS_recursively_delete_directory()", |fs| {
        fs.remove_dir_recursive(a.path)
    })?;
    Ok(Message {
        message: "LittleFS successfully deleted directory!",
    })
}

/// Read up to `max` bytes (`length` 0 = `max`).
fn read_into<'b>(a: &FsReadFileArgs<'_>, buf: &'b mut [u8]) -> TcmdResult<&'b mut [u8]> {
    let n = match a.length as usize {
        0 => buf.len(),
        l => l.min(buf.len()),
    };
    let got = lfs(1, "Error reading file", |fs| {
        fs.read_file(a.path, a.offset, &mut buf[..n])
    })?;
    Ok(&mut buf[..got])
}

pub fn fs_read_file_hex(a: &FsReadFileArgs<'_>, out: &mut Response) -> u8 {
    #[derive(Serialize)]
    struct R<'a> {
        data_hex: Hex<'a>,
    }
    let mut buf = [0u8; 2048];
    respond(out, read_into(a, &mut buf).map(|d| R { data_hex: Hex(d) }))
}

pub fn fs_read_text_file(a: &FsReadFileArgs<'_>, out: &mut Response) -> u8 {
    #[derive(Serialize)]
    struct R<'a> {
        text: &'a str,
    }
    // shortcut: 3000-byte cap leaves room for JSON escaping; read with offset for more.
    let mut buf = [0u8; 3000];
    let r = read_into(a, &mut buf).map(|d| {
        // Replace invalid UTF-8 with '?' so it can be sent as a JSON string.
        let mut i = 0;
        while let Err(e) = core::str::from_utf8(&d[i..]) {
            let bad = i + e.valid_up_to();
            d[bad] = b'?';
            i = bad + 1;
        }
        R {
            text: core::str::from_utf8(d).unwrap_or(""),
        }
    });
    respond(out, r)
}

#[derive(Serialize)]
pub struct Sha256Result {
    sha256: heapless::String<64>,
    offset: u32,
    length: u32,
    file_size: u32,
}

pub fn fs_read_file_sha256_hash_json(a: &FsReadFileArgs<'_>) -> TcmdResult<Sha256Result> {
    let (hash, length, file_size) = lfs(1, "Error calculating SHA256", |fs| {
        fs.with_file(a.path, OpenFlags::READ, |f| {
            let size = f.size()?;
            let mut left =
                if a.length == 0 { u32::MAX } else { a.length }.min(size.saturating_sub(a.offset));
            let length = left;
            f.seek(a.offset)?;
            let mut h = sha2::Sha256::new();
            let mut buf = [0u8; 512];
            while left > 0 {
                let n = f.read(&mut buf[..(left as usize).min(512)])?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
                left -= n as u32;
                watchdog::pet_if_due();
            }
            Ok((h.finalize(), length, size))
        })
    })?;
    let mut sha256 = heapless::String::new();
    let _ = waxsat_obc_telecommands::hex::encode_to(&mut sha256, &hash, "");
    sha256.make_ascii_lowercase();
    Ok(Sha256Result {
        sha256,
        offset: a.offset,
        length,
        file_size,
    })
}

pub fn fs_demo_write_then_read(a: &FsPathArgs<'_>) -> TcmdResult<OwnedMessage> {
    let content = OwnedMessage::new(format_args!(
        "Hello, World! Write timestamp: {}",
        Instant::now().as_millis()
    ));
    lfs(1, "LittleFS writing error", |fs| {
        fs.write_file(a.path, content.message.as_bytes())
    })?;
    let mut buf = [0u8; 200];
    let n = lfs(2, "LittleFS reading error", |fs| {
        fs.read_file(a.path, 0, &mut buf)
    })?;
    Ok(OwnedMessage::new(format_args!(
        "LittleFS Successfully Read File '{}'. System uptime: {}, File Content: '{}'!",
        a.path,
        Instant::now().as_millis(),
        core::str::from_utf8(&buf[..n]).unwrap_or("<binary>")
    )))
}

pub fn fs_demo_write_random_data(a: &FsDemoWriteRandomDataArgs<'_>) -> TcmdResult<OwnedMessage> {
    let written = lfs(1, "LittleFS write error", |fs| {
        fs.with_file(a.path, OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE, |f| {
            let header = OwnedMessage::new(format_args!(
                "Filling file with pseudorandom data.\nFile name: {}\nFile size: {}\nRandomness amount: {}\n",
                a.path, a.file_size, a.randomness_amount
            ));
            // C writes the header plus its NUL terminator.
            let mut written = f.write(header.message.as_bytes())? as u32;
            written += f.write(&[0])? as u32;
            let mut buf = [0u8; 1024];
            while written < a.file_size {
                crate::crypto::random_bytes(&mut buf);
                match a.randomness_amount {
                    0 => {
                        let b = buf[0];
                        buf.fill(b);
                    }
                    255 => {}
                    m => buf.iter_mut().for_each(|b| *b %= m),
                }
                let n = buf.len().min((a.file_size - written) as usize);
                f.write(&buf[..n])?;
                written += n as u32;
                watchdog::pet_if_due();
            }
            Ok(written)
        })
    })?;
    Ok(OwnedMessage::new(format_args!(
        "File filled with random data. File Name: {}, File Size: {}, Randomness Amount: {}.",
        a.path, written, a.randomness_amount
    )))
}

#[derive(Serialize)]
pub struct BenchmarkTimes {
    /// Open + write all chunks + close.
    write_ms: u64,
    /// Open + read all chunks + close.
    read_ms: u64,
}

#[derive(Serialize)]
pub struct Benchmark {
    same_file: BenchmarkTimes,
    new_file: BenchmarkTimes,
}

const MAX_BENCHMARK_CHUNK: usize = 4096;

/// C: `LFS_benchmark_write_read()`. Writes `count` chunks of a pattern then reads and verifies
/// them by XOR checksum.
// shortcut: times open+io+close together (the C timed each phase), split if needed for tuning.
fn benchmark(path: &str, chunk: &[u8], count: u16) -> Result<BenchmarkTimes, LfsError> {
    fs::with(|fs| {
        let t = Instant::now();
        let mut expected = 0u8;
        fs.with_file(
            path,
            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE,
            |f| {
                for _ in 0..count {
                    f.write(chunk)?;
                    expected = chunk.iter().fold(expected, |c, b| c ^ b);
                    watchdog::pet_if_due();
                }
                Ok(())
            },
        )?;
        let write_ms = t.elapsed().as_millis();
        let t = Instant::now();
        let mut buf = [0u8; MAX_BENCHMARK_CHUNK];
        let got = fs.with_file(path, OpenFlags::READ, |f| {
            let mut c = 0u8;
            for _ in 0..count {
                let n = f.read(&mut buf[..chunk.len()])?;
                c = buf[..n].iter().fold(c, |c, b| c ^ b);
                watchdog::pet_if_due();
            }
            Ok(c)
        })?;
        let read_ms = t.elapsed().as_millis();
        if got != expected {
            return Err(LfsError::CORRUPT);
        }
        Ok(BenchmarkTimes { write_ms, read_ms })
    })
}

pub fn fs_benchmark_write_read(a: &FsBenchmarkArgs) -> TcmdResult<Benchmark> {
    let size = usize::from(a.write_chunk_size);
    if size == 0 || size > MAX_BENCHMARK_CHUNK {
        return Err(tcmd_err!(
            1,
            "write_chunk_size must be 1 to {}",
            MAX_BENCHMARK_CHUNK
        ));
    }
    let mut chunk = [0u8; MAX_BENCHMARK_CHUNK];
    for (i, b) in chunk.iter_mut().enumerate() {
        *b = ((i + 42) % 256) as u8;
    }
    let chunk = &chunk[..size];
    let same_file = benchmark("benchmark_test.txt", chunk, a.write_chunk_count)
        .map_err(|e| tcmd_err!(1, "Benchmark (same file) failed. Error: {}", e))?;
    let _ = fs::with(|fs| fs.make_dir("benchmark_write_read"));
    let path = OwnedMessage::new(format_args!(
        "benchmark_write_read/benchmark_test_{}.txt",
        Instant::now().as_millis()
    ));
    let new_file = benchmark(&path.message, chunk, a.write_chunk_count)
        .map_err(|e| tcmd_err!(1, "Benchmark (new file) failed. Error: {}", e))?;
    Ok(Benchmark {
        same_file,
        new_file,
    })
}

#[derive(Serialize)]
pub struct FsStats {
    fs_used_size_bytes: u32,
    fs_total_size_bytes: u32,
    used_percent: f32,
    fs_used_size_blocks: u32,
    info: FsInfo,
}

pub fn fs_get_filesystem_stats_json() -> TcmdResult<FsStats> {
    let (info, used) = lfs(1, "LFS_get_filesystem_stats_json()", |fs| {
        Ok((fs.fs_stat()?, fs.used_blocks()?))
    })?;
    Ok(FsStats {
        fs_used_size_bytes: used * info.block_size,
        fs_total_size_bytes: info.block_count * info.block_size,
        used_percent: used as f32 * 100.0 / info.block_count as f32,
        fs_used_size_blocks: used,
        info,
    })
}

static ENCODER: Shared<Encoder> = Shared::new(Encoder::new());

pub fn fs_compress_file_with_heatshrink(a: &FsCompressArgs<'_>) -> TcmdResult<OwnedMessage> {
    // Input chunk; one sink call can flush a whole window: 9/8 * 4096 bytes of output, max.
    const IN_CHUNK: usize = 512;
    let mut input = [0u8; IN_CHUNK];
    let mut output: heapless::Vec<u8, { (1usize << heatshrink::MAX_WINDOW_BITS) * 9 / 8 + 16 }> =
        heapless::Vec::new();
    let r = ENCODER.try_with(|enc| {
        enc.reset(a.window_sz2, a.lookahead_sz2).map_err(|()| {
            tcmd_err!(
                1,
                "Invalid window_sz2/lookahead_sz2: need {}..={} and {}..window_sz2",
                heatshrink::MIN_WINDOW_BITS,
                heatshrink::MAX_WINDOW_BITS,
                heatshrink::MIN_LOOKAHEAD_BITS
            )
        })?;
        lfs(2, "LFS_compress_lfs_file_with_heatshrink()", |fs| {
            fs.write_file(a.dest_path, &[])?;
            let mut bits = BitState::default();
            let mut offset = 0u32;
            loop {
                // Two files can't be open at once with this wrapper: reopen the source per chunk.
                let n = fs.read_file(a.src_path, offset, &mut input)?;
                offset += n as u32;
                output.clear();
                if n == 0 {
                    enc.finish(&mut |b| output.push(b).unwrap_or(()), &mut bits);
                } else {
                    enc.sink(
                        &input[..n],
                        &mut |b| output.push(b).unwrap_or(()),
                        &mut bits,
                    );
                }
                if !output.is_empty() {
                    fs.append_file(a.dest_path, &output)?;
                }
                watchdog::pet_if_due();
                if n == 0 {
                    return Ok(offset);
                }
            }
        })
    });
    let in_size = r.ok_or_else(|| tcmd_err!(2, "Compressor busy"))??;
    let out_size = lfs(2, "LFS_file_size()", |fs| fs.file_size(a.dest_path))?;
    Ok(OwnedMessage::new(format_args!(
        "Compression succeeded. {} bytes -> {} bytes ({:.3}x) with window_sz2={}, lookahead_sz2={}",
        in_size,
        out_size,
        out_size as f32 / in_size.max(1) as f32,
        a.window_sz2,
        a.lookahead_sz2
    )))
}

/// Feed the file through `m`, calling `on_match(offset)` until it returns `true`.
fn search(path: &str, needle: &[u8], mut on_match: impl FnMut(u64) -> bool) -> TcmdResult<()> {
    if needle.is_empty() {
        return Err(tcmd_err!(1, "Empty needle"));
    }
    lfs(1, "Search error", |fs| {
        fs.with_file(path, OpenFlags::READ, |f| {
            let mut m = Matcher::new(needle);
            let mut buf = [0u8; 256];
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    return Ok(());
                }
                for &b in &buf[..n] {
                    if let Some(off) = m.push(b) {
                        if on_match(off) {
                            return Ok(());
                        }
                    }
                }
                watchdog::pet_if_due();
            }
        })
    })
}

#[derive(Serialize)]
pub struct Count {
    pub count: u32,
}

pub fn fs_count_occurrences(path: &str, needle: &[u8]) -> TcmdResult<Count> {
    let mut count = 0;
    search(path, needle, |_| {
        count += 1;
        false
    })?;
    Ok(Count { count })
}

#[derive(Serialize)]
pub struct Occurrence {
    n: u16,
    offset: u64,
}

pub fn fs_find_nth_occurrence(path: &str, needle: &[u8], n: u16) -> TcmdResult<Occurrence> {
    if n == 0 {
        return Err(tcmd_err!(1, "Invalid occurrence index"));
    }
    let (mut seen, mut found) = (0u16, None);
    search(path, needle, |off| {
        seen += 1;
        if seen == n {
            found = Some(off);
        }
        found.is_some()
    })?;
    let offset =
        found.ok_or_else(|| tcmd_err!(3, "Occurrence #{} not found ({} found)", n, seen))?;
    Ok(Occurrence { n, offset })
}
