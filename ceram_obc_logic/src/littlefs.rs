//! LittleFS wrapper over the C littlefs (via `littlefs2-sys`), mirroring `littlefs_helper.c`.
//!
//! The raw bindings are used (rather than the `littlefs2` crate) so the C configuration can be
//! matched exactly, in particular `metadata_max` (which bounds compaction time, avoiding watchdog
//! resets) and `block_cycles`.
//!
//! littlefs keeps pointers to its config and to open files, so [`LittleFs`] must live in a
//! `'static` location and files are only available inside closures (they never move).

use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;

use littlefs2_sys as ll;
use serde::Serialize;

/// Max path length (excluding the terminator), as in CTS-SAT-1.
pub const LFS_MAX_PATH_LENGTH: usize = 199;
/// Largest supported cache (= page) size.
pub const MAX_CACHE_SIZE: usize = 2048;
const LOOKAHEAD_SIZE: usize = 128;

/// A raw block device. Errors are negative LFS-style codes.
pub trait BlockDevice {
    /// # Errors
    /// Negative error code.
    fn read(&mut self, block: u32, off: u32, buf: &mut [u8]) -> Result<(), i32>;
    /// # Errors
    /// Negative error code.
    fn prog(&mut self, block: u32, off: u32, data: &[u8]) -> Result<(), i32>;
    /// # Errors
    /// Negative error code.
    fn erase(&mut self, block: u32) -> Result<(), i32>;
}

#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub read_size: u32,
    pub prog_size: u32,
    pub block_size: u32,
    pub block_count: u32,
    pub block_cycles: i32,
    pub cache_size: u32,
    pub metadata_max: u32,
}

/// The flight configuration: one MT29F1G NAND chip (2048-byte pages, 64 pages/block, 1024 blocks).
pub const NAND_GEOMETRY: Geometry = Geometry {
    read_size: 2048,
    prog_size: 2048,
    block_size: 2048 * 64,
    block_count: 1024,
    block_cycles: 500,
    cache_size: 2048,
    metadata_max: 1024 * 8,
};

/// A littlefs error code (negative), or one of the wrapper's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LfsError(pub i32);

impl LfsError {
    pub const IO: Self = Self(ll::lfs_error_LFS_ERR_IO);
    pub const CORRUPT: Self = Self(ll::lfs_error_LFS_ERR_CORRUPT);
    pub const NOENT: Self = Self(ll::lfs_error_LFS_ERR_NOENT);
    pub const EXIST: Self = Self(ll::lfs_error_LFS_ERR_EXIST);
    pub const NOTDIR: Self = Self(ll::lfs_error_LFS_ERR_NOTDIR);
    pub const ISDIR: Self = Self(ll::lfs_error_LFS_ERR_ISDIR);
    pub const NOTEMPTY: Self = Self(ll::lfs_error_LFS_ERR_NOTEMPTY);
    pub const INVAL: Self = Self(ll::lfs_error_LFS_ERR_INVAL);
    pub const NOSPC: Self = Self(ll::lfs_error_LFS_ERR_NOSPC);
    pub const NAMETOOLONG: Self = Self(ll::lfs_error_LFS_ERR_NAMETOOLONG);
    /// Wrapper-specific: filesystem not mounted (and mounting was not attempted).
    pub const NOT_MOUNTED: Self = Self(-1000);
    /// Wrapper-specific: e.g. formatting while mounted.
    pub const ALREADY_MOUNTED: Self = Self(-1001);

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self.0 {
            -5 => "LFS_ERR_IO",
            -84 => "LFS_ERR_CORRUPT",
            -2 => "LFS_ERR_NOENT",
            -17 => "LFS_ERR_EXIST",
            -20 => "LFS_ERR_NOTDIR",
            -21 => "LFS_ERR_ISDIR",
            -39 => "LFS_ERR_NOTEMPTY",
            -9 => "LFS_ERR_BADF",
            -27 => "LFS_ERR_FBIG",
            -22 => "LFS_ERR_INVAL",
            -28 => "LFS_ERR_NOSPC",
            -12 => "LFS_ERR_NOMEM",
            -61 => "LFS_ERR_NOATTR",
            -36 => "LFS_ERR_NAMETOOLONG",
            -1000 => "NOT_MOUNTED",
            -1001 => "ALREADY_MOUNTED",
            _ => "LFS_ERR_UNKNOWN",
        }
    }
}

impl core::fmt::Display for LfsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} ({})", self.name(), self.0)
    }
}

pub type LfsResult<T> = Result<T, LfsError>;

#[allow(clippy::cast_sign_loss)]
fn check(rc: c_int) -> LfsResult<u32> {
    if rc < 0 { Err(LfsError(rc)) } else { Ok(rc as u32) }
}

/// File open flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenFlags(pub c_int);

impl OpenFlags {
    pub const READ: Self = Self(ll::lfs_open_flags_LFS_O_RDONLY as c_int);
    pub const WRITE: Self = Self(ll::lfs_open_flags_LFS_O_WRONLY as c_int);
    pub const READ_WRITE: Self = Self(ll::lfs_open_flags_LFS_O_RDWR as c_int);
    pub const CREATE: Self = Self(ll::lfs_open_flags_LFS_O_CREAT as c_int);
    pub const EXCL: Self = Self(ll::lfs_open_flags_LFS_O_EXCL as c_int);
    pub const TRUNCATE: Self = Self(ll::lfs_open_flags_LFS_O_TRUNC as c_int);
    pub const APPEND: Self = Self(ll::lfs_open_flags_LFS_O_APPEND as c_int);
}

impl core::ops::BitOr for OpenFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// A null-terminated path.
struct CPath([u8; LFS_MAX_PATH_LENGTH + 1]);

impl CPath {
    fn new(path: &str) -> LfsResult<Self> {
        if path.len() > LFS_MAX_PATH_LENGTH || path.as_bytes().contains(&0) {
            return Err(LfsError::NAMETOOLONG);
        }
        let mut buf = [0u8; LFS_MAX_PATH_LENGTH + 1];
        buf[..path.len()].copy_from_slice(path.as_bytes());
        Ok(Self(buf))
    }
    const fn ptr(&self) -> *const core::ffi::c_char {
        self.0.as_ptr().cast()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum EntryType {
    File,
    Dir,
}

#[derive(Clone, Debug, Serialize)]
pub struct DirEntry {
    pub name: heapless::String<{ LFS_MAX_PATH_LENGTH }>,
    #[serde(rename = "type")]
    pub entry_type: EntryType,
    pub size: u32,
}

impl DirEntry {
    fn from_info(info: &ll::lfs_info) -> Self {
        let raw = &info.name;
        let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
        #[allow(clippy::cast_sign_loss)]
        let bytes: heapless::Vec<u8, 256> = raw[..len].iter().map(|&c| c as u8).collect();
        let mut name = heapless::String::new();
        let _ = name.push_str(core::str::from_utf8(&bytes).unwrap_or("?"));
        Self {
            name,
            entry_type: if u32::from(info.type_) == ll::lfs_type_LFS_TYPE_DIR { EntryType::Dir } else { EntryType::File },
            size: info.size,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct FsInfo {
    pub disk_version: u32,
    pub block_size: u32,
    pub block_count: u32,
    pub name_max: u32,
    pub file_max: u32,
    pub attr_max: u32,
}

pub struct LittleFs {
    lfs: MaybeUninit<ll::lfs_t>,
    cfg: ll::lfs_config,
    read_buf: [u8; MAX_CACHE_SIZE],
    prog_buf: [u8; MAX_CACHE_SIZE],
    lookahead_buf: [u8; LOOKAHEAD_SIZE],
    dev: &'static mut dyn BlockDevice,
    mounted: bool,
}

unsafe extern "C" fn cb_read(c: *const ll::lfs_config, block: ll::lfs_block_t, off: ll::lfs_off_t, buffer: *mut c_void, size: ll::lfs_size_t) -> c_int {
    // SAFETY: `context` points at the `dev` field of a pinned `LittleFs`; buffers come from littlefs.
    unsafe {
        let dev = &mut *((*c).context.cast::<&'static mut dyn BlockDevice>());
        let buf = core::slice::from_raw_parts_mut(buffer.cast::<u8>(), size as usize);
        dev.read(block, off, buf).map_or_else(|e| e, |()| 0)
    }
}

unsafe extern "C" fn cb_prog(c: *const ll::lfs_config, block: ll::lfs_block_t, off: ll::lfs_off_t, buffer: *const c_void, size: ll::lfs_size_t) -> c_int {
    // SAFETY: as in `cb_read`.
    unsafe {
        let dev = &mut *((*c).context.cast::<&'static mut dyn BlockDevice>());
        let buf = core::slice::from_raw_parts(buffer.cast::<u8>(), size as usize);
        dev.prog(block, off, buf).map_or_else(|e| e, |()| 0)
    }
}

unsafe extern "C" fn cb_erase(c: *const ll::lfs_config, block: ll::lfs_block_t) -> c_int {
    // SAFETY: as in `cb_read`.
    unsafe {
        let dev = &mut *((*c).context.cast::<&'static mut dyn BlockDevice>());
        dev.erase(block).map_or_else(|e| e, |()| 0)
    }
}

/// No caching below littlefs, so sync is a no-op (per the littlefs README).
const unsafe extern "C" fn cb_sync(_c: *const ll::lfs_config) -> c_int {
    0
}

/// An open file, valid only inside [`LittleFs::with_file`].
pub struct File<'a> {
    lfs: *mut ll::lfs_t,
    file: *mut ll::lfs_file_t,
    _marker: core::marker::PhantomData<&'a mut ()>,
}

impl File<'_> {
    /// # Errors
    /// LFS error.
    pub fn read(&mut self, buf: &mut [u8]) -> LfsResult<usize> {
        // SAFETY: pointers are valid for the lifetime of this `File`.
        #[allow(clippy::cast_possible_truncation)]
        check(unsafe { ll::lfs_file_read(self.lfs, self.file, buf.as_mut_ptr().cast(), buf.len() as u32) }).map(|n| n as usize)
    }
    /// Reads until `buf` is full or EOF.
    ///
    /// # Errors
    /// LFS error.
    pub fn read_full(&mut self, buf: &mut [u8]) -> LfsResult<usize> {
        let mut total = 0;
        while total < buf.len() {
            let n = self.read(&mut buf[total..])?;
            if n == 0 {
                break;
            }
            total += n;
        }
        Ok(total)
    }
    /// # Errors
    /// LFS error.
    pub fn write(&mut self, data: &[u8]) -> LfsResult<usize> {
        // SAFETY: as above.
        #[allow(clippy::cast_possible_truncation)]
        check(unsafe { ll::lfs_file_write(self.lfs, self.file, data.as_ptr().cast(), data.len() as u32) }).map(|n| n as usize)
    }
    /// Seek to an absolute offset.
    ///
    /// # Errors
    /// LFS error.
    pub fn seek(&mut self, offset: u32) -> LfsResult<u32> {
        // SAFETY: as above.
        #[allow(clippy::cast_possible_wrap)]
        check(unsafe { ll::lfs_file_seek(self.lfs, self.file, offset as i32, ll::lfs_whence_flags_LFS_SEEK_SET as c_int) })
    }
    /// # Errors
    /// LFS error.
    pub fn size(&mut self) -> LfsResult<u32> {
        // SAFETY: as above.
        check(unsafe { ll::lfs_file_size(self.lfs, self.file) })
    }
    /// # Errors
    /// LFS error.
    pub fn sync(&mut self) -> LfsResult<()> {
        // SAFETY: as above.
        check(unsafe { ll::lfs_file_sync(self.lfs, self.file) }).map(|_| ())
    }
    /// # Errors
    /// LFS error.
    pub fn truncate(&mut self, size: u32) -> LfsResult<()> {
        // SAFETY: as above.
        check(unsafe { ll::lfs_file_truncate(self.lfs, self.file, size) }).map(|_| ())
    }
}

impl LittleFs {
    #[must_use]
    pub fn new(geometry: Geometry, dev: &'static mut dyn BlockDevice) -> Self {
        assert!(geometry.cache_size as usize <= MAX_CACHE_SIZE);
        // SAFETY: lfs_config is a plain C struct; all-zero is a valid "unset" value.
        let mut cfg: ll::lfs_config = unsafe { core::mem::zeroed() };
        cfg.read = Some(cb_read);
        cfg.prog = Some(cb_prog);
        cfg.erase = Some(cb_erase);
        cfg.sync = Some(cb_sync);
        cfg.read_size = geometry.read_size;
        cfg.prog_size = geometry.prog_size;
        cfg.block_size = geometry.block_size;
        cfg.block_count = geometry.block_count;
        cfg.block_cycles = geometry.block_cycles;
        cfg.cache_size = geometry.cache_size;
        #[allow(clippy::cast_possible_truncation)]
        {
            cfg.lookahead_size = LOOKAHEAD_SIZE as u32;
        }
        cfg.compact_thresh = u32::MAX; // C: -1 (disabled).
        cfg.metadata_max = geometry.metadata_max;
        Self {
            lfs: MaybeUninit::zeroed(),
            cfg,
            read_buf: [0; MAX_CACHE_SIZE],
            prog_buf: [0; MAX_CACHE_SIZE],
            lookahead_buf: [0; LOOKAHEAD_SIZE],
            dev,
            mounted: false,
        }
    }

    /// Point the config at this struct's buffers. Called before every littlefs call; the struct
    /// must not move between calls while mounted (it lives in a `'static`).
    fn fix_pointers(&mut self) {
        self.cfg.context = core::ptr::from_mut(&mut self.dev).cast();
        self.cfg.read_buffer = self.read_buf.as_mut_ptr().cast();
        self.cfg.prog_buffer = self.prog_buf.as_mut_ptr().cast();
        self.cfg.lookahead_buffer = self.lookahead_buf.as_mut_ptr().cast();
    }

    fn raw(&mut self) -> *mut ll::lfs_t {
        self.fix_pointers();
        self.lfs.as_mut_ptr()
    }

    #[must_use]
    pub const fn is_mounted(&self) -> bool {
        self.mounted
    }

    /// Direct access to the block device (e.g. for raw flash telecommands).
    pub fn device(&mut self) -> &mut dyn BlockDevice {
        self.dev
    }

    /// # Errors
    /// `ALREADY_MOUNTED`, or LFS error.
    pub fn format(&mut self) -> LfsResult<()> {
        if self.mounted {
            return Err(LfsError::ALREADY_MOUNTED);
        }
        let lfs = self.raw();
        // SAFETY: lfs/cfg are valid and pinned.
        check(unsafe { ll::lfs_format(lfs, &raw const self.cfg) }).map(|_| ())
    }

    /// # Errors
    /// `ALREADY_MOUNTED`, or LFS error.
    pub fn mount(&mut self) -> LfsResult<()> {
        if self.mounted {
            return Err(LfsError::ALREADY_MOUNTED);
        }
        let lfs = self.raw();
        // SAFETY: as above.
        check(unsafe { ll::lfs_mount(lfs, &raw const self.cfg) })?;
        self.mounted = true;
        Ok(())
    }

    /// # Errors
    /// `NOT_MOUNTED`, or LFS error.
    pub fn unmount(&mut self) -> LfsResult<()> {
        if !self.mounted {
            return Err(LfsError::NOT_MOUNTED);
        }
        let lfs = self.raw();
        // Even if unmounting fails, consider it unmounted (as in C `LFS_ensure_unmounted`).
        self.mounted = false;
        // SAFETY: as above.
        check(unsafe { ll::lfs_unmount(lfs) }).map(|_| ())
    }

    /// Mount if not mounted. Returns `Ok(true)` if a mount was performed.
    ///
    /// # Errors
    /// LFS mount error.
    pub fn ensure_mounted(&mut self) -> LfsResult<bool> {
        if self.mounted {
            return Ok(false);
        }
        self.mount().map(|()| true)
    }

    /// # Errors
    /// LFS error.
    pub fn ensure_unmounted(&mut self) -> LfsResult<()> {
        if self.mounted { self.unmount() } else { Ok(()) }
    }

    fn mounted_raw(&mut self) -> LfsResult<*mut ll::lfs_t> {
        self.ensure_mounted()?;
        Ok(self.raw())
    }

    /// # Errors
    /// LFS error (`EXIST` if it already exists).
    pub fn make_dir(&mut self, path: &str) -> LfsResult<()> {
        let p = CPath::new(path)?;
        let lfs = self.mounted_raw()?;
        // SAFETY: lfs is mounted; path is null-terminated.
        check(unsafe { ll::lfs_mkdir(lfs, p.ptr()) }).map(|_| ())
    }

    /// Remove a file or an empty directory.
    ///
    /// # Errors
    /// LFS error.
    pub fn remove(&mut self, path: &str) -> LfsResult<()> {
        let p = CPath::new(path)?;
        let lfs = self.mounted_raw()?;
        // SAFETY: as above.
        check(unsafe { ll::lfs_remove(lfs, p.ptr()) }).map(|_| ())
    }

    /// # Errors
    /// LFS error.
    pub fn rename(&mut self, from: &str, to: &str) -> LfsResult<()> {
        let a = CPath::new(from)?;
        let b = CPath::new(to)?;
        let lfs = self.mounted_raw()?;
        // SAFETY: as above.
        check(unsafe { ll::lfs_rename(lfs, a.ptr(), b.ptr()) }).map(|_| ())
    }

    /// # Errors
    /// LFS error (`NOENT` if missing).
    pub fn stat(&mut self, path: &str) -> LfsResult<DirEntry> {
        let p = CPath::new(path)?;
        let lfs = self.mounted_raw()?;
        // SAFETY: lfs_info is plain data.
        let mut info: ll::lfs_info = unsafe { core::mem::zeroed() };
        // SAFETY: as above.
        check(unsafe { ll::lfs_stat(lfs, p.ptr(), &raw mut info) })?;
        Ok(DirEntry::from_info(&info))
    }

    /// Filesystem info (C: `lfs_fs_stat`): (disk_version, block_size, block_count, name_max, file_max, attr_max).
    ///
    /// # Errors
    /// LFS error.
    pub fn fs_stat(&mut self) -> LfsResult<FsInfo> {
        let lfs = self.mounted_raw()?;
        // SAFETY: plain data out-parameter.
        let mut info: ll::lfs_fsinfo = unsafe { core::mem::zeroed() };
        check(unsafe { ll::lfs_fs_stat(lfs, &raw mut info) })?;
        Ok(FsInfo {
            disk_version: info.disk_version,
            block_size: info.block_size,
            block_count: info.block_count,
            name_max: info.name_max,
            file_max: info.file_max,
            attr_max: info.attr_max,
        })
    }

    /// Number of blocks in use.
    ///
    /// # Errors
    /// LFS error.
    pub fn used_blocks(&mut self) -> LfsResult<u32> {
        let lfs = self.mounted_raw()?;
        // SAFETY: as above.
        check(unsafe { ll::lfs_fs_size(lfs) })
    }

    #[must_use]
    pub const fn geometry_block_count(&self) -> u32 {
        self.cfg.block_count
    }
    #[must_use]
    pub const fn geometry_block_size(&self) -> u32 {
        self.cfg.block_size
    }

    /// Run garbage collection (compaction) proactively.
    ///
    /// # Errors
    /// LFS error.
    pub fn gc(&mut self) -> LfsResult<()> {
        let lfs = self.mounted_raw()?;
        // SAFETY: as above.
        check(unsafe { ll::lfs_fs_gc(lfs) }).map(|_| ())
    }

    /// Iterate a directory (skipping `.` and `..`). `f` returns `false` to stop early.
    ///
    /// # Errors
    /// LFS error.
    pub fn list_dir(&mut self, path: &str, mut f: impl FnMut(&DirEntry) -> bool) -> LfsResult<()> {
        let p = CPath::new(path)?;
        let lfs = self.mounted_raw()?;
        // SAFETY: plain data; `dir` stays in this frame while open.
        let mut dir: ll::lfs_dir_t = unsafe { core::mem::zeroed() };
        check(unsafe { ll::lfs_dir_open(lfs, &raw mut dir, p.ptr()) })?;
        let mut result = Ok(());
        loop {
            // SAFETY: as above.
            let mut info: ll::lfs_info = unsafe { core::mem::zeroed() };
            let rc = unsafe { ll::lfs_dir_read(lfs, &raw mut dir, &raw mut info) };
            if rc < 0 {
                result = Err(LfsError(rc));
                break;
            }
            if rc == 0 {
                break;
            }
            let entry = DirEntry::from_info(&info);
            if entry.name == "." || entry.name == ".." {
                continue;
            }
            if !f(&entry) {
                break;
            }
        }
        // SAFETY: as above.
        let close = check(unsafe { ll::lfs_dir_close(lfs, &raw mut dir) });
        result.and(close.map(|_| ()))
    }

    /// Delete a directory with all its contents (C: `LFS_recursively_delete_directory`).
    ///
    /// # Errors
    /// LFS error.
    pub fn remove_dir_recursive(&mut self, path: &str) -> LfsResult<()> {
        self.remove_dir_recursive_depth(path, 0)
    }

    fn remove_dir_recursive_depth(&mut self, path: &str, depth: u8) -> LfsResult<()> {
        if depth > 16 {
            return Err(LfsError::INVAL);
        }
        // Delete children one at a time, re-listing after each (can't modify while iterating).
        loop {
            let mut child: Option<DirEntry> = None;
            self.list_dir(path, |e| {
                child = Some(e.clone());
                false
            })?;
            let Some(child) = child else { break };
            let mut child_path: heapless::String<{ LFS_MAX_PATH_LENGTH }> = heapless::String::new();
            for part in [path.trim_end_matches('/'), "/", child.name.as_str()] {
                child_path.push_str(part).map_err(|_| LfsError::NAMETOOLONG)?;
            }
            match child.entry_type {
                EntryType::File => self.remove(&child_path)?,
                EntryType::Dir => self.remove_dir_recursive_depth(&child_path, depth + 1)?,
            }
        }
        self.remove(path)
    }

    /// Open a file and run `f` on it. The file is closed afterwards, and a close error is
    /// reported if `f` succeeded.
    ///
    /// # Errors
    /// LFS error from open, `f`, or close.
    pub fn with_file<R>(&mut self, path: &str, flags: OpenFlags, f: impl FnOnce(&mut File<'_>) -> LfsResult<R>) -> LfsResult<R> {
        let p = CPath::new(path)?;
        let lfs = self.mounted_raw()?;
        let mut cache = [0u8; MAX_CACHE_SIZE];
        // SAFETY: plain C structs; `file`, `fcfg` and `cache` stay in this frame while open.
        let mut fcfg: ll::lfs_file_config = unsafe { core::mem::zeroed() };
        fcfg.buffer = cache.as_mut_ptr().cast();
        let mut file: ll::lfs_file_t = unsafe { core::mem::zeroed() };
        check(unsafe { ll::lfs_file_opencfg(lfs, &raw mut file, p.ptr(), flags.0, &raw const fcfg) })?;
        let result = f(&mut File { lfs, file: &raw mut file, _marker: core::marker::PhantomData });
        // SAFETY: file was opened above.
        let close = check(unsafe { ll::lfs_file_close(lfs, &raw mut file) });
        let r = result?;
        close?;
        Ok(r)
    }

    /// Write (create/truncate) a whole file.
    ///
    /// # Errors
    /// LFS error.
    pub fn write_file(&mut self, path: &str, data: &[u8]) -> LfsResult<()> {
        self.with_file(path, OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE, |f| f.write(data).map(|_| ()))
    }

    /// Append to a file (creating it if needed).
    ///
    /// # Errors
    /// LFS error.
    pub fn append_file(&mut self, path: &str, data: &[u8]) -> LfsResult<()> {
        self.with_file(path, OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::APPEND, |f| f.write(data).map(|_| ()))
    }

    /// Write at `offset`, creating the file and zero-filling any gap.
    ///
    /// # Errors
    /// LFS error.
    pub fn write_file_with_offset(&mut self, path: &str, offset: u32, data: &[u8]) -> LfsResult<()> {
        self.with_file(path, OpenFlags::READ_WRITE | OpenFlags::CREATE, |f| {
            f.seek(offset)?;
            f.write(data).map(|_| ())
        })
    }

    /// Read up to `buf.len()` bytes starting at `offset`. Returns bytes read.
    ///
    /// # Errors
    /// LFS error.
    pub fn read_file(&mut self, path: &str, offset: u32, buf: &mut [u8]) -> LfsResult<usize> {
        self.with_file(path, OpenFlags::READ, |f| {
            f.seek(offset)?;
            f.read_full(buf)
        })
    }

    /// # Errors
    /// LFS error.
    pub fn file_size(&mut self, path: &str) -> LfsResult<u32> {
        self.with_file(path, OpenFlags::READ, |f| f.size())
    }
}

/// A RAM-backed block device, for host tests.
#[cfg(test)]
pub mod ram {
    use super::{BlockDevice, Geometry};
    use std::vec::Vec;

    pub const TEST_GEOMETRY: Geometry = Geometry {
        read_size: 256,
        prog_size: 256,
        block_size: 4096,
        block_count: 64,
        block_cycles: 500,
        cache_size: 256,
        metadata_max: 0,
    };

    pub struct RamDisk(pub Vec<u8>);

    impl RamDisk {
        #[must_use]
        pub fn new() -> Self {
            Self(std::vec![0xFF; (TEST_GEOMETRY.block_size * TEST_GEOMETRY.block_count) as usize])
        }
        fn at(block: u32, off: u32) -> usize {
            (block * TEST_GEOMETRY.block_size + off) as usize
        }
    }

    impl BlockDevice for RamDisk {
        fn read(&mut self, block: u32, off: u32, buf: &mut [u8]) -> Result<(), i32> {
            let a = Self::at(block, off);
            buf.copy_from_slice(&self.0[a..a + buf.len()]);
            Ok(())
        }
        fn prog(&mut self, block: u32, off: u32, data: &[u8]) -> Result<(), i32> {
            let a = Self::at(block, off);
            self.0[a..a + data.len()].copy_from_slice(data);
            Ok(())
        }
        fn erase(&mut self, block: u32) -> Result<(), i32> {
            let a = Self::at(block, 0);
            self.0[a..a + TEST_GEOMETRY.block_size as usize].fill(0xFF);
            Ok(())
        }
    }

    /// A freshly formatted and mounted filesystem.
    #[must_use]
    pub fn new_test_fs() -> &'static mut super::LittleFs {
        let dev: &'static mut RamDisk = std::boxed::Box::leak(std::boxed::Box::new(RamDisk::new()));
        let fs = std::boxed::Box::leak(std::boxed::Box::new(super::LittleFs::new(TEST_GEOMETRY, dev)));
        fs.format().unwrap();
        fs.mount().unwrap();
        fs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_roundtrip() {
        let fs = ram::new_test_fs();
        fs.write_file("a.txt", b"hello").unwrap();
        fs.append_file("a.txt", b" world").unwrap();
        let mut buf = [0u8; 32];
        let n = fs.read_file("a.txt", 0, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"hello world");
        let n = fs.read_file("a.txt", 6, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"world");
        assert_eq!(fs.file_size("a.txt").unwrap(), 11);
        fs.write_file_with_offset("b.bin", 4, b"xy").unwrap();
        let n = fs.read_file("b.bin", 0, &mut buf).unwrap();
        assert_eq!(&buf[..n], &[0, 0, 0, 0, b'x', b'y']);
        assert_eq!(fs.read_file("missing", 0, &mut buf), Err(LfsError::NOENT));
    }

    #[test]
    fn test_dirs_and_recursive_delete() {
        let fs = ram::new_test_fs();
        fs.make_dir("d").unwrap();
        assert_eq!(fs.make_dir("d"), Err(LfsError::EXIST));
        fs.make_dir("d/e").unwrap();
        fs.write_file("d/1.txt", b"1").unwrap();
        fs.write_file("d/e/2.txt", b"22").unwrap();
        let mut names = std::vec::Vec::new();
        fs.list_dir("d", |e| {
            names.push((e.name.to_string(), e.entry_type, e.size));
            true
        })
        .unwrap();
        names.sort();
        assert_eq!(names, [("1.txt".into(), EntryType::File, 1), ("e".into(), EntryType::Dir, 0)]);
        assert_eq!(fs.remove("d"), Err(LfsError::NOTEMPTY));
        fs.remove_dir_recursive("d").unwrap();
        assert_eq!(fs.stat("d").unwrap_err(), LfsError::NOENT);
    }

    #[test]
    fn test_mount_cycle() {
        let fs = ram::new_test_fs();
        fs.write_file("persist", b"yes").unwrap();
        assert_eq!(fs.format(), Err(LfsError::ALREADY_MOUNTED));
        fs.unmount().unwrap();
        assert!(fs.ensure_mounted().unwrap());
        assert_eq!(fs.file_size("persist").unwrap(), 3);
        assert!(fs.used_blocks().unwrap() >= 2);
    }
}
