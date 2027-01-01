// SPDX-License-Identifier: GPL-3.0-or-later
//! The method definitions of the interfaces the daemon serves and calls.
//!
//! These are the definitions of `hexagonrpcd/interface/*.c` and
//! `libhexagonrpc/interface/remotectl.c`; the comments give the IDL.

use crate::def::{Arg, MethodDef};

use Arg::{BlobSeq, OutBlob, OutBlobSeq, Word32, Word64};

/// The handle of the remote processor's `adsp_listener` interface.
pub const ADSP_LISTENER_HANDLE: u32 = 3;

/// The handle of the remote processor's (and our) `remotectl` interface.
pub const REMOTECTL_HANDLE: u32 = 0;

// ---- adsp_listener (called on the remote processor) ----------------------

/// `long init2()`
pub static ADSP_LISTENER_INIT2: MethodDef = MethodDef::plain(3);

/// `long next2(in invoke_ctx prevCtx, in long prevResult, in sequence<octet>
/// outBufs, rout invoke_ctx ctx, rout remote_handle handle, rout uint32 sc,
/// rout sequence<octet> inBufs, rout long inBufsLenReq)`
pub static ADSP_LISTENER_NEXT2: MethodDef = MethodDef::flat(
    4,
    &[Word32, Word32, BlobSeq(1), OutBlob(4), OutBlob(4), OutBlob(4), OutBlob(4), OutBlobSeq(1)],
);

/// `long get_in_bufs2(in invoke_ctx ctx, in long offset, rout sequence<octet>
/// bufs, rout long bufsLenReq)`: the part of the input of call `ctx` that did
/// not fit in the buffer given to `next2`, from `offset` on.
pub static ADSP_LISTENER_GET_IN_BUFS2: MethodDef = MethodDef::flat(5, &[Word32, Word32, OutBlob(4), OutBlobSeq(1)]);

// ---- adsp_default_listener (called on the remote processor) --------------

/// `long register()`
pub static ADSP_DEFAULT_LISTENER_REGISTER: MethodDef = MethodDef::plain(0);

// ---- remotectl (served, and called on the remote processor) --------------

/// `long open(in string name, rout long handle, rout string dlerror,
/// rout long nErr)`
pub static REMOTECTL_OPEN: MethodDef = MethodDef::flat(0, &[BlobSeq(1), OutBlob(4), OutBlobSeq(1), OutBlob(4)]);

/// `long close(in long handle, rout string dlerror, rout long nErr)`
pub static REMOTECTL_CLOSE: MethodDef = MethodDef::flat(1, &[Word32, OutBlobSeq(1), OutBlob(4)]);

// ---- apps_std (served) ---------------------------------------------------

/// `long freopen(in FILE sin, in string mode, rout FILE psout)` (defined but
/// not served, like in the C version)
pub static APPS_STD_FREOPEN: MethodDef = MethodDef::flat(1, &[Word32, OutBlob(4), OutBlobSeq(1)]);

/// `long fflush(in FILE sin)`
pub static APPS_STD_FFLUSH: MethodDef = MethodDef::flat(2, &[Word32]);

/// `long fclose(in FILE sin)`
pub static APPS_STD_FCLOSE: MethodDef = MethodDef::flat(3, &[Word32]);

/// `long fread(in FILE sin, rout sequence<byte> buf, rout long bytesRead,
/// rout long bEOF)` (the IDL order differs, the layout is this one)
pub static APPS_STD_FREAD: MethodDef = MethodDef::flat(4, &[Word32, OutBlob(4), OutBlob(4), OutBlobSeq(1)]);

/// `long fwrite(in FILE sin, in sequence<byte> buf, rout long bytesWritten,
/// rout long bEOF)`
pub static APPS_STD_FWRITE: MethodDef = MethodDef::flat(5, &[Word32, BlobSeq(1), OutBlob(4), OutBlob(4)]);

/// `long fseek(in FILE sin, in long offset, in SEEK whence)`
pub static APPS_STD_FSEEK: MethodDef = MethodDef::flat(9, &[Word32, Word32, Word32]);

/// `long fopen_with_env(in string envvarname, in string delim, in string
/// name, in string mode, rout FILE psout)`
pub static APPS_STD_FOPEN_WITH_ENV: MethodDef =
    MethodDef::flat(19, &[BlobSeq(1), BlobSeq(1), BlobSeq(1), BlobSeq(1), OutBlob(4)]);

/// `long fsync(in FILE sin)`
pub static APPS_STD_FSYNC: MethodDef = MethodDef::flat(23, &[Word32]);

/// `long fremove(in string name)`
pub static APPS_STD_FREMOVE: MethodDef = MethodDef::flat(24, &[BlobSeq(1)]);

/// `long opendir(in string name, rout DIR dir)`
pub static APPS_STD_OPENDIR: MethodDef = MethodDef::flat(26, &[BlobSeq(1), OutBlob(8)]);

/// `long closedir(in DIR dir)`
pub static APPS_STD_CLOSEDIR: MethodDef = MethodDef::flat(27, &[Word64]);

/// `long readdir(in DIR dir, rout DIRENT dirent, rout long bEOF)`: the dirent
/// is a 32-bit inode number and a 255-byte name, padded to 4 bytes.
pub static APPS_STD_READDIR: MethodDef = MethodDef::flat(28, &[Word64, OutBlob(4), OutBlob(256), OutBlob(4)]);

/// `long mkdir(in string name, in long mode)`
pub static APPS_STD_MKDIR: MethodDef = MethodDef::flat(29, &[BlobSeq(1), Word32]);

/// `long rmdir(in string name)`
pub static APPS_STD_RMDIR: MethodDef = MethodDef::flat(30, &[BlobSeq(1)]);

/// `long stat(in string name, rout STAT stat)`
pub static APPS_STD_STAT: MethodDef = MethodDef::flat(
    31,
    &[
        BlobSeq(1),
        OutBlob(8), // tsz
        OutBlob(8), // dev
        OutBlob(8), // ino
        OutBlob(4), // mode
        OutBlob(4), // nlink
        OutBlob(8), // rdev
        OutBlob(8), // size
        OutBlob(8), // atime
        OutBlob(8), // atimensec
        OutBlob(8), // mtime
        OutBlob(8), // mtimensec
        OutBlob(8), // ctime
        OutBlob(8), // ctimensec
    ],
);

/// `long ftrunc(in FILE sin, in long offset)`
pub static APPS_STD_FTRUNC: MethodDef = MethodDef::flat(32, &[Word32, Word32]);

/// `long frename(in string oldname, in string newname)`
pub static APPS_STD_FRENAME: MethodDef = MethodDef::flat(33, &[BlobSeq(1), BlobSeq(1)]);

// ---- apps_mem (served) ---------------------------------------------------

/// `long request_map64(in long heapid, in uint32 lflags, in uint32 rflags,
/// in uint64 vin, in int64 len, rout uint64 vapps, rout uint64 vadsp)`; the
/// fourth word is padding before the 64-bit words.
pub static APPS_MEM_REQUEST_MAP64: MethodDef =
    MethodDef::flat(2, &[Word32, Word32, Word32, Word32, Word64, Word64, OutBlob(8), OutBlob(8)]);
