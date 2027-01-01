// SPDX-License-Identifier: GPL-3.0-or-later
//! What HexagonFS needs from the operating system.

use core::ffi::CStr;

use crate::Errno;

/// How a file for writing is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}

/// The open mode of a file that may be created (`fopen()` modes `w`, `a`, `r+`
/// and friends). Only these flags exist, so no other open flag can reach the
/// operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenMode {
    pub access: Access,
    pub create: bool,
    pub truncate: bool,
    pub append: bool,
    pub exclusive: bool,
}

impl OpenMode {
    /// Whether this mode changes or creates anything.
    pub fn writes(&self) -> bool {
        self.access != Access::Read || self.create || self.truncate
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whence {
    Set,
    Cur,
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timespec {
    pub sec: i64,
    pub nsec: i64,
}

/// What HexagonFS uses of the status of a real file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhysStat {
    pub is_dir: bool,
    pub size: u64,
    pub atime: Timespec,
    pub mtime: Timespec,
    pub ctime: Timespec,
}

/// The status the remote processor sees. Device, inode, link count and
/// special-device numbers are always 0, as in the C version.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub mode: u32,
    pub size: u64,
    pub atime: Timespec,
    pub mtime: Timespec,
    pub ctime: Timespec,
}

pub const S_IFDIR: u32 = 0o040000;
pub const S_IFREG: u32 = 0o100000;

/// The operating system. Each method is one system call on an open file or
/// directory (`File`), never on a path from the root of the real file system
/// except [`Os::open`], which only receives the paths of the tree.
///
/// Names are single path segments: no slash, not `.` or `..`.
pub trait Os {
    /// An open file or directory; closed when dropped.
    type File;
    /// A directory stream; closed when dropped.
    type Dir;

    /// Open a path of the tree for reading (a directory if `dir`).
    fn open(&self, path: &CStr, dir: bool) -> Result<Self::File, Errno>;
    /// Open `name` in `dir` for reading (it must be a directory if
    /// `expect_dir`). With `no_follow`, a symbolic link at `name` is refused
    /// (`ELOOP`) instead of followed.
    fn open_at(&self, dir: &Self::File, name: &CStr, expect_dir: bool, no_follow: bool) -> Result<Self::File, Errno>;
    /// Open or create `name` in `dir` (mode 0644, never through a symbolic
    /// link at `name`).
    fn create_at(&self, dir: &Self::File, name: &CStr, mode: OpenMode) -> Result<Self::File, Errno>;

    /// One `read(2)`.
    fn read(&self, file: &Self::File, buf: &mut [u8]) -> Result<usize, Errno>;
    /// One `write(2)`.
    fn write(&self, file: &Self::File, buf: &[u8]) -> Result<usize, Errno>;
    fn seek(&self, file: &Self::File, off: i64, whence: Whence) -> Result<(), Errno>;
    fn stat(&self, file: &Self::File) -> Result<PhysStat, Errno>;
    fn fsync(&self, file: &Self::File) -> Result<(), Errno>;
    fn truncate(&self, file: &Self::File, len: u64) -> Result<(), Errno>;

    fn rename_at(&self, old_dir: &Self::File, old: &CStr, new_dir: &Self::File, new: &CStr) -> Result<(), Errno>;
    fn unlink_at(&self, dir: &Self::File, name: &CStr, is_dir: bool) -> Result<(), Errno>;
    fn mkdir_at(&self, dir: &Self::File, name: &CStr, mode: u32) -> Result<(), Errno>;

    /// Start reading the entries of an open directory.
    fn open_dir(&self, dir: &Self::File) -> Result<Self::Dir, Errno>;
    /// The name of the next entry, `None` at the end. The name lives in the
    /// directory stream and is valid until the next call (like `readdir(3)`).
    fn read_dir<'d>(&self, dir: &'d mut Self::Dir) -> Result<Option<&'d [u8]>, Errno>;
}
