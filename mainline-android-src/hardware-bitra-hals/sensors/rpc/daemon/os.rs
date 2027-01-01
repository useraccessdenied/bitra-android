// SPDX-License-Identifier: GPL-3.0-or-later
//! HexagonFS on the real file system.

use std::ffi::CStr;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;

use hexagonfs::{Access, Errno, OpenMode, Os, PhysStat, Timespec, Whence};
use hexagonrpc_sys::fs::{self as sysfs, Dir, Flags};

/// The operating system the daemon runs on.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealOs;

fn errno(e: io::Error) -> Errno {
    Errno(e.raw_os_error().unwrap_or(Errno::EIO.0))
}

fn read_flags(expect_dir: bool, no_follow: bool) -> Flags {
    Flags { directory: expect_dir, no_follow, ..Flags::default() }
}

fn create_flags(mode: OpenMode) -> Flags {
    Flags {
        write: mode.access == Access::Write,
        read_write: mode.access == Access::ReadWrite,
        create: mode.create,
        truncate: mode.truncate,
        append: mode.append,
        exclusive: mode.exclusive,
        directory: false,
        // Never write through a symbolic link at the last segment.
        no_follow: true,
    }
}

impl Os for RealOs {
    type File = File;
    type Dir = Dir;

    fn open(&self, path: &CStr, dir: bool) -> Result<File, Errno> {
        sysfs::open_read(path, dir).map(File::from).map_err(errno)
    }

    fn open_at(&self, dir: &File, name: &CStr, expect_dir: bool, no_follow: bool) -> Result<File, Errno> {
        sysfs::open_at(dir.as_fd(), name, read_flags(expect_dir, no_follow)).map(File::from).map_err(errno)
    }

    fn create_at(&self, dir: &File, name: &CStr, mode: OpenMode) -> Result<File, Errno> {
        sysfs::open_at(dir.as_fd(), name, create_flags(mode)).map(File::from).map_err(errno)
    }

    fn read(&self, file: &File, buf: &mut [u8]) -> Result<usize, Errno> {
        (&*file).read(buf).map_err(errno)
    }

    fn write(&self, file: &File, buf: &[u8]) -> Result<usize, Errno> {
        (&*file).write(buf).map_err(errno)
    }

    fn seek(&self, file: &File, off: i64, whence: Whence) -> Result<(), Errno> {
        let pos = match whence {
            Whence::Set => SeekFrom::Start(u64::try_from(off).map_err(|_| Errno::EINVAL)?),
            Whence::Cur => SeekFrom::Current(off),
            Whence::End => SeekFrom::End(off),
        };
        (&*file).seek(pos).map(drop).map_err(errno)
    }

    fn stat(&self, file: &File) -> Result<PhysStat, Errno> {
        let m = file.metadata().map_err(errno)?;
        Ok(PhysStat {
            is_dir: m.is_dir(),
            size: m.len(),
            atime: Timespec { sec: m.atime(), nsec: m.atime_nsec() },
            mtime: Timespec { sec: m.mtime(), nsec: m.mtime_nsec() },
            ctime: Timespec { sec: m.ctime(), nsec: m.ctime_nsec() },
        })
    }

    fn fsync(&self, file: &File) -> Result<(), Errno> {
        file.sync_all().map_err(errno)
    }

    fn truncate(&self, file: &File, len: u64) -> Result<(), Errno> {
        file.set_len(len).map_err(errno)
    }

    fn rename_at(&self, old_dir: &File, old: &CStr, new_dir: &File, new: &CStr) -> Result<(), Errno> {
        sysfs::rename_at(old_dir.as_fd(), old, new_dir.as_fd(), new).map_err(errno)
    }

    fn unlink_at(&self, dir: &File, name: &CStr, is_dir: bool) -> Result<(), Errno> {
        sysfs::unlink_at(dir.as_fd(), name, is_dir).map_err(errno)
    }

    fn mkdir_at(&self, dir: &File, name: &CStr, mode: u32) -> Result<(), Errno> {
        sysfs::mkdir_at(dir.as_fd(), name, mode).map_err(errno)
    }

    fn open_dir(&self, dir: &File) -> Result<Dir, Errno> {
        Dir::open(dir.as_fd()).map_err(errno)
    }

    fn read_dir<'d>(&self, dir: &'d mut Dir) -> Result<Option<&'d [u8]>, Errno> {
        dir.next_name().map(|n| n.map(CStr::to_bytes)).map_err(errno)
    }
}
