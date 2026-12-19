//! `exec_blob_from_fs`: load position-independent Thumb code from a file into RAM and call it.
//! Port of `TCMDEXEC_exec_blob_from_fs()`. Blob ABI (as C):
//! `uint8_t blob(const char* args, char* response, uint16_t response_len)`.

use waxsat_obc_telecommands::args::system::ExecBlobFromFsArgs;

use crate::shared::Shared;
use crate::tcmd::{Response, TCMD_MAX_RESPONSE_LEN, respond};
use crate::{fs, tcmd_err};

const BLOB_BUFFER_LEN: usize = 20480;

/// Word-aligned so Thumb instructions are aligned.
#[repr(C, align(8))]
struct BlobBuffer([u8; BLOB_BUFFER_LEN]);

// shortcut: one static buffer for every `where_to_load` (C used malloc or the two MPI buffers);
// split it if blobs must survive across calls.
static BLOB: Shared<BlobBuffer> = Shared::new(BlobBuffer([0; BLOB_BUFFER_LEN]));

type BlobEntry = unsafe extern "C" fn(args: *const u8, response: *mut u8, response_len: u16) -> u8;

pub fn exec_blob_from_fs(a: &ExecBlobFromFsArgs<'_>, out: &mut Response) -> u8 {
    if a.where_to_load > 2 {
        return respond::<()>(
            out,
            Err(tcmd_err!(
                99,
                "Error parsing args: where_to_load must be 0, 1 or 2"
            )),
        );
    }
    let mut args = [0u8; 256];
    if a.blob_args.len() >= args.len() {
        return respond::<()>(out, Err(tcmd_err!(99, "blob_args too long")));
    }
    args[..a.blob_args.len()].copy_from_slice(a.blob_args.as_bytes());

    let r = BLOB.try_with(|b| {
        b.0.fill(0);
        let n = fs::with(|f| f.read_file(a.file_path, 0, &mut b.0));
        match n {
            Ok(n) if n > 0 => {}
            Ok(n) => return Err(tcmd_err!(99, "ERR: lfs_read_file failed ({})", n)),
            Err(e) => return Err(tcmd_err!(99, "ERR: lfs_read_file failed ({})", e)),
        }
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        let mut resp = [0u8; TCMD_MAX_RESPONSE_LEN];
        // SAFETY: none possible; running uploaded machine code is the point of this telecommand
        // (expert-only). +1 selects Thumb mode.
        let code = unsafe {
            let entry: BlobEntry = core::mem::transmute((b.0.as_ptr() as usize) | 1);
            entry(args.as_ptr(), resp.as_mut_ptr(), resp.len() as u16)
        };
        resp[resp.len() - 1] = 0; // In case the blob forgot to terminate.
        let len = resp.iter().position(|&c| c == 0).unwrap_or(0);
        out.clear();
        let _ = out.extend_from_slice(&resp[..len]);
        Ok(code)
    });
    match r {
        Some(Ok(code)) => code,
        Some(Err(e)) => respond::<()>(out, Err(e)),
        None => respond::<()>(out, Err(tcmd_err!(99, "Blob buffer busy"))),
    }
}
