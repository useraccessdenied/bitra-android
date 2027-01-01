// SPDX-License-Identifier: GPL-3.0-or-later
//! `apps_std`: the C standard I/O of the remote processor, on the served tree
//! (`apps_std.c`).
//!
//! File numbers are those of [`hexagonfs::Fs`]. The root and the two search
//! directories (`ADSP_LIBRARY_PATH`, `ADSP_AVS_CFG_PATH`) hold the first
//! numbers and cannot be closed by the remote processor. Names are resolved
//! from the root (absolute) or from the search directory or root, depending
//! on the method, as in the C version. Writes only succeed below a writable
//! mapping (`-w`); everywhere else the remote processor gets a failure.

use hexagonfs::{Access, Errno, Fs, OpenMode, Os, Whence};
use hexagonrpc_wire::def::MethodDef;
use hexagonrpc_wire::{InBufs, OutBufs, aee, bytes, methods};

use crate::service::{MethodResult, Service};
use crate::show::Show;

pub const FFLUSH: u32 = 2;
pub const FCLOSE: u32 = 3;
pub const FREAD: u32 = 4;
pub const FWRITE: u32 = 5;
pub const FSEEK: u32 = 9;
pub const FOPEN_WITH_ENV: u32 = 19;
pub const FSYNC: u32 = 23;
pub const FREMOVE: u32 = 24;
pub const OPENDIR: u32 = 26;
pub const CLOSEDIR: u32 = 27;
pub const READDIR: u32 = 28;
pub const MKDIR: u32 = 29;
pub const RMDIR: u32 = 30;
pub const STAT: u32 = 31;
pub const FTRUNC: u32 = 32;
pub const FRENAME: u32 = 33;

/// The search directories, as paths of the served tree.
const AVS_CFG_DIR: &[u8] = b"/vendor/etc/acdbdata/";
const LIBRARY_DIR: &[u8] = b"/usr/lib/qcom/adsp/";

/// Bytes of a directory entry name, with its terminator (`char name[255]`).
const DIRENT_NAME: usize = 255;

pub struct AppsStd<O: Os> {
    fs: Fs<O>,
    root: u32,
    avs_cfg_dir: Result<u32, Errno>,
    library_dir: Result<u32, Errno>,
}

impl<O: Os> std::fmt::Debug for AppsStd<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppsStd")
            .field("fs", &self.fs)
            .field("root", &self.root)
            .field("avs_cfg_dir", &self.avs_cfg_dir)
            .field("library_dir", &self.library_dir)
            .finish()
    }
}

/// Translate an `fopen()` mode: `r`, `w` or `a`, then any of `+` and `b`.
/// Only the modes that make sense for a remote processor are accepted.
fn parse_mode(mode: &[u8]) -> Option<OpenMode> {
    let (&kind, rest) = mode.split_first()?;
    if !rest.iter().all(|&c| c == b'+' || c == b'b') {
        return None;
    }
    let plus = rest.contains(&b'+');
    let write = if plus { Access::ReadWrite } else { Access::Write };
    let none = OpenMode { access: Access::Read, create: false, truncate: false, append: false, exclusive: false };
    Some(match kind {
        b'r' => OpenMode { access: if plus { Access::ReadWrite } else { Access::Read }, ..none },
        b'w' => OpenMode { access: write, create: true, truncate: true, ..none },
        b'a' => OpenMode { access: write, create: true, append: true, ..none },
        _ => return None,
    })
}

/// Word `i` of the primary input.
fn word(inp: &InBufs<'_>, i: usize) -> Result<u32, u32> {
    bytes::u32_at(inp.primary(), i * 4).ok_or(aee::EBADPARM)
}

/// A 64-bit word at byte `off` of the primary input.
fn word64(inp: &InBufs<'_>, off: usize) -> Result<u64, u32> {
    bytes::u64_at(inp.primary(), off).ok_or(aee::EBADPARM)
}

/// String argument `i` (an input buffer ending with NUL), up to its first NUL.
fn string<'a>(inp: &InBufs<'a>, i: usize) -> Result<&'a [u8], u32> {
    let buf = inp.get(i).ok_or(aee::EBADPARM)?;
    if !bytes::is_cstring(buf) {
        return Err(aee::EBADPARM);
    }
    Ok(bytes::until_nul(buf))
}

fn put(out: &mut OutBufs<'_>, words: &[(usize, u32)]) -> MethodResult {
    let prim = out.get_mut(0).ok_or(aee::EBADPARM)?;
    for &(off, v) in words {
        bytes::put_u32(prim, off, v).ok_or(aee::EBADPARM)?;
    }
    Ok(())
}

impl<O: Os> AppsStd<O> {
    /// Open the root and the search directories of `fs`.
    pub fn new(mut fs: Fs<O>) -> Result<Self, Errno> {
        let root = fs.open_root()?;
        let avs_cfg_dir = fs.open_at(root, AVS_CFG_DIR);
        let library_dir = fs.open_at(root, LIBRARY_DIR);
        Ok(Self { fs, root, avs_cfg_dir, library_dir })
    }

    pub fn fs(&self) -> &Fs<O> {
        &self.fs
    }

    /// The root and the search directories belong to the daemon: every
    /// other file refers to them.
    fn is_internal(&self, fd: u32) -> bool {
        fd == self.root || self.avs_cfg_dir == Ok(fd) || self.library_dir == Ok(fd)
    }

    /// Close a file number of the remote processor.
    fn close_fd(&mut self, fd: u64) -> MethodResult {
        let fd = u32::try_from(fd).map_err(|_| aee::EFAILED)?;
        if self.is_internal(fd) {
            eprintln!("Refusing to close internal file descriptor {fd}");
            return Err(aee::EBADPARM);
        }
        self.fs.close(fd).map_err(|e| {
            eprintln!("Could not close: {e}");
            aee::EFAILED
        })
    }

    /// File I/O completes immediately: there is nothing to flush.
    fn fflush(&mut self) -> MethodResult {
        Ok(())
    }

    fn fclose(&mut self, inp: &InBufs<'_>) -> MethodResult {
        self.close_fd(u64::from(word(inp, 0)?))
    }

    fn fread(&mut self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        let (fd, want) = (word(inp, 0)?, word(inp, 1)?);
        let (prim, buf) = out.pair_mut(0, 1).ok_or(aee::EBADPARM)?;
        // The output buffer was sized from the request; never read past it.
        let want = buf.len().min(want as usize);
        let dst = buf.get_mut(..want).ok_or(aee::EBADPARM)?;
        let got = self.fs.read(fd, dst).map_err(|e| {
            eprintln!("Could not read file: {e}");
            aee::EFAILED
        })?;
        let got = u32::try_from(got).map_err(|_| aee::EFAILED)?;
        bytes::put_u32(prim, 0, got).ok_or(aee::EBADPARM)?;
        bytes::put_u32(prim, 4, u32::from((got as usize) < want)).ok_or(aee::EBADPARM)
    }

    fn fwrite(&mut self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        let (fd, size) = (word(inp, 0)?, word(inp, 1)?);
        let data = inp.get(1).ok_or(aee::EBADPARM)?;
        if data.len() != size as usize {
            return Err(aee::EBADPARM);
        }
        let n = self.fs.write(fd, data).map_err(|e| {
            eprintln!("Could not write file: {e}");
            aee::EFAILED
        })?;
        put(out, &[(0, u32::try_from(n).map_err(|_| aee::EFAILED)?), (4, 0)])
    }

    fn fseek(&mut self, inp: &InBufs<'_>) -> MethodResult {
        let fd = word(inp, 0)?;
        // `long offset`: signed (the C version zero-extended it).
        let off = i64::from(word(inp, 1)? as i32);
        let whence = match word(inp, 2)? {
            0 => Whence::Set,
            1 => Whence::Cur,
            2 => Whence::End,
            w => {
                eprintln!("Unknown seek origin {w}");
                return Err(aee::EBADPARM);
            }
        };
        self.fs.seek(fd, off, whence).map_err(|e| {
            eprintln!("Could not seek stream: {e}");
            aee::EFAILED
        })
    }

    fn fopen_with_env(&mut self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        // The environment variable, name and mode must be NUL-terminated.
        let (env, name, mode) = (string(inp, 1)?, string(inp, 3)?, string(inp, 4)?);
        let Some(mode) = parse_mode(mode) else {
            eprintln!("Unsupported open mode \"{}\" for {}", Show(mode), Show(name));
            return Err(aee::EBADPARM);
        };
        let dir = match env {
            b"ADSP_LIBRARY_PATH" => self.library_dir,
            b"ADSP_AVS_CFG_PATH" => self.avs_cfg_dir,
            _ => {
                eprintln!("Unknown search directory {}", Show(env));
                return Err(aee::EBADPARM);
            }
        };
        let dir = dir.map_err(|e| {
            eprintln!("Could not open virtual {}: {e}", Show(env));
            aee::EFAILED
        })?;
        let opened = if mode.writes() { self.fs.create(dir, name, mode) } else { self.fs.open_at(dir, name) };
        let fd = opened.map_err(|e| {
            eprintln!("Could not open {}: {e}", Show(name));
            aee::EFAILED
        })?;
        put(out, &[(0, fd)])
    }

    fn fsync(&mut self, inp: &InBufs<'_>) -> MethodResult {
        self.fs.fsync(word(inp, 0)?).map_err(|e| {
            eprintln!("Could not sync file: {e}");
            aee::EFAILED
        })
    }

    fn remove(&mut self, inp: &InBufs<'_>, is_dir: bool) -> MethodResult {
        let name = string(inp, 1)?;
        self.fs.unlink(self.root, name, is_dir).map_err(|e| {
            eprintln!("Could not remove {}: {e}", Show(name));
            aee::EFAILED
        })
    }

    fn opendir(&mut self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        let name = string(inp, 1)?;
        let fd = self.fs.open_at(self.root, name).map_err(|e| {
            eprintln!("Could not open {}: {e}", Show(name));
            aee::EFAILED
        })?;
        let prim = out.get_mut(0).ok_or(aee::EBADPARM)?;
        bytes::put_u64(prim, 0, u64::from(fd)).ok_or(aee::EBADPARM)
    }

    fn closedir(&mut self, inp: &InBufs<'_>) -> MethodResult {
        self.close_fd(word64(inp, 0)?)
    }

    fn readdir(&mut self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        let fd = u32::try_from(word64(inp, 0)?).map_err(|_| aee::EFAILED)?;
        let prim = out.get_mut(0).ok_or(aee::EBADPARM)?;
        // inode (always 0), name, padding, end-of-directory flag
        let name = prim.get_mut(4..4 + DIRENT_NAME).ok_or(aee::EBADPARM)?;
        self.fs.read_dir(fd, name).map_err(|e| {
            eprintln!("Could not read from directory: {e}");
            aee::EFAILED
        })?;
        let at_end = name.first() == Some(&0);
        bytes::put_u32(prim, 0, 0).ok_or(aee::EBADPARM)?;
        bytes::put_u32(prim, 4 + 256, u32::from(at_end)).ok_or(aee::EBADPARM)
    }

    fn mkdir(&mut self, inp: &InBufs<'_>) -> MethodResult {
        let (name, mode) = (string(inp, 1)?, word(inp, 1)?);
        self.fs.mkdir(self.root, name, mode).map_err(|e| {
            eprintln!("Could not create directory {}: {e}", Show(name));
            aee::EFAILED
        })
    }

    fn stat(&mut self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        let name = string(inp, 1)?;
        // Relative names are looked up in the library directory.
        let dir = self.library_dir.unwrap_or(u32::MAX);
        let fd = self.fs.open_at(dir, name).map_err(|e| {
            eprintln!("Could not open {}: {e}", Show(name));
            aee::EFAILED
        })?;
        let st = self.fs.stat(fd);
        // Just opened by us, so closing cannot fail.
        let _ = self.fs.close(fd);
        let st = st.map_err(|e| {
            eprintln!("Could not stat {}: {e}", Show(name));
            aee::EFAILED
        })?;

        let prim = out.get_mut(0).ok_or(aee::EBADPARM)?;
        // tsz, dev, ino: 0
        let fields: [(usize, u64); 7] = [
            (40, st.size),
            (48, st.atime.sec as u64),
            (56, st.atime.nsec as u64),
            (64, st.mtime.sec as u64),
            (72, st.mtime.nsec as u64),
            (80, st.ctime.sec as u64),
            (88, st.ctime.nsec as u64),
        ];
        bytes::put_u32(prim, 24, st.mode).ok_or(aee::EBADPARM)?; // nlink (28) and rdev (32): 0
        for (off, v) in fields {
            bytes::put_u64(prim, off, v).ok_or(aee::EBADPARM)?;
        }
        Ok(())
    }

    fn ftrunc(&mut self, inp: &InBufs<'_>) -> MethodResult {
        // The method number is above 30, so it is word 0.
        let (fd, len) = (word(inp, 1)?, word(inp, 2)? as i32);
        let len = u64::try_from(len).map_err(|_| aee::EBADPARM)?;
        self.fs.truncate(fd, len).map_err(|e| {
            eprintln!("Could not truncate file: {e}");
            aee::EFAILED
        })
    }

    fn frename(&mut self, inp: &InBufs<'_>) -> MethodResult {
        let (old, new) = (string(inp, 1)?, string(inp, 2)?);
        self.fs.rename(self.root, old, new).map_err(|e| {
            eprintln!("Could not rename {} to {}: {e}", Show(old), Show(new));
            aee::EFAILED
        })
    }
}

impl<O: Os> Service for AppsStd<O> {
    fn name(&self) -> &'static str {
        "apps_std"
    }

    fn method(&self, id: u32) -> Option<&'static MethodDef> {
        Some(match id {
            FFLUSH => &methods::APPS_STD_FFLUSH,
            FCLOSE => &methods::APPS_STD_FCLOSE,
            FREAD => &methods::APPS_STD_FREAD,
            FWRITE => &methods::APPS_STD_FWRITE,
            FSEEK => &methods::APPS_STD_FSEEK,
            FOPEN_WITH_ENV => &methods::APPS_STD_FOPEN_WITH_ENV,
            FSYNC => &methods::APPS_STD_FSYNC,
            FREMOVE => &methods::APPS_STD_FREMOVE,
            OPENDIR => &methods::APPS_STD_OPENDIR,
            CLOSEDIR => &methods::APPS_STD_CLOSEDIR,
            READDIR => &methods::APPS_STD_READDIR,
            MKDIR => &methods::APPS_STD_MKDIR,
            RMDIR => &methods::APPS_STD_RMDIR,
            STAT => &methods::APPS_STD_STAT,
            FTRUNC => &methods::APPS_STD_FTRUNC,
            FRENAME => &methods::APPS_STD_FRENAME,
            _ => return None,
        })
    }

    fn call(&mut self, id: u32, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        match id {
            FFLUSH => self.fflush(),
            FCLOSE => self.fclose(inp),
            FREAD => self.fread(inp, out),
            FWRITE => self.fwrite(inp, out),
            FSEEK => self.fseek(inp),
            FOPEN_WITH_ENV => self.fopen_with_env(inp, out),
            FSYNC => self.fsync(inp),
            FREMOVE => self.remove(inp, false),
            OPENDIR => self.opendir(inp, out),
            CLOSEDIR => self.closedir(inp),
            READDIR => self.readdir(inp, out),
            MKDIR => self.mkdir(inp),
            RMDIR => self.remove(inp, true),
            STAT => self.stat(inp, out),
            FTRUNC => self.ftrunc(inp),
            FRENAME => self.frename(inp),
            _ => Err(aee::EUNSUPPORTED),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        let m = |s: &[u8]| parse_mode(s).map(|m| (m.access, m.create, m.truncate, m.append));
        assert_eq!(m(b"r"), Some((Access::Read, false, false, false)));
        assert_eq!(m(b"rb"), Some((Access::Read, false, false, false)));
        assert_eq!(m(b"r+"), Some((Access::ReadWrite, false, false, false)));
        assert_eq!(m(b"w"), Some((Access::Write, true, true, false)));
        assert_eq!(m(b"wb+"), Some((Access::ReadWrite, true, true, false)));
        assert_eq!(m(b"a"), Some((Access::Write, true, false, true)));
        assert_eq!(m(b"a+"), Some((Access::ReadWrite, true, false, true)));
        for bad in [&b""[..], b"x", b"wz", b"rw", b"+r", b"r b"] {
            assert_eq!(m(bad), None, "{:?}", Show(bad));
        }
        assert!(!parse_mode(b"r").unwrap().writes());
        assert!(parse_mode(b"r+").unwrap().writes());
    }
}
