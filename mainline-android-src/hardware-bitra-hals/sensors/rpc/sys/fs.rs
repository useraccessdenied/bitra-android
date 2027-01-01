// SPDX-License-Identifier: GPL-3.0-or-later
//! File calls relative to an open directory, and directory streams.

use std::ffi::{CStr, c_int};
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd};
use std::ptr::NonNull;

use crate::ffi;

/// How to open a file with [`open_at`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub write: bool,
    pub read_write: bool,
    pub create: bool,
    pub truncate: bool,
    pub append: bool,
    pub exclusive: bool,
    /// Fail unless it is a directory.
    pub directory: bool,
    /// Fail if the last component is a symbolic link.
    pub no_follow: bool,
}

impl Flags {
    fn bits(self) -> c_int {
        let access = match (self.read_write, self.write) {
            (true, _) => ffi::O_RDWR,
            (false, true) => ffi::O_WRONLY,
            (false, false) => ffi::O_RDONLY,
        };
        let opt = |on: bool, bit: c_int| if on { bit } else { 0 };
        access
            | ffi::O_CLOEXEC
            | opt(self.create, ffi::O_CREAT)
            | opt(self.truncate, ffi::O_TRUNC)
            | opt(self.append, ffi::O_APPEND)
            | opt(self.exclusive, ffi::O_EXCL)
            | opt(self.directory, ffi::O_DIRECTORY)
            | opt(self.no_follow, ffi::O_NOFOLLOW)
    }
}

/// The result of a call that returns -1 and sets `errno` on failure.
fn check(ret: c_int) -> io::Result<c_int> {
    if ret < 0 { Err(io::Error::last_os_error()) } else { Ok(ret) }
}

/// Take ownership of a file descriptor the kernel just returned.
fn owned(fd: c_int) -> OwnedFd {
    // SAFETY: `fd` was just returned by a successful open call and nothing
    // else owns it.
    unsafe { OwnedFd::from_raw_fd(fd) }
}

/// Open `name` in directory `dir`; files are created with mode 0644.
/// The file descriptor is closed on exec.
pub fn open_at(dir: BorrowedFd<'_>, name: &CStr, flags: Flags) -> io::Result<OwnedFd> {
    let mode: std::ffi::c_uint = 0o644;
    // SAFETY: `name` is a valid C string for the duration of the call, `dir`
    // is an open file descriptor, and the mode matches the variadic `mode_t`.
    let fd = check(unsafe { ffi::openat(dir.as_raw_fd(), name.as_ptr(), flags.bits(), mode) })?;
    Ok(owned(fd))
}

/// Open `path` (of the served tree) for reading; a directory if `directory`.
/// The file descriptor is closed on exec.
pub fn open_read(path: &CStr, directory: bool) -> io::Result<OwnedFd> {
    let flags = Flags { directory, ..Flags::default() };
    // SAFETY: `path` is a valid C string for the duration of the call; no
    // mode argument is needed without O_CREAT.
    let fd = check(unsafe { ffi::open(path.as_ptr(), flags.bits()) })?;
    Ok(owned(fd))
}

/// Open the FastRPC device for reading and writing. Unlike every other file
/// of the daemon it is inherited by the client programs it starts.
pub fn open_device(path: &CStr) -> io::Result<OwnedFd> {
    // SAFETY: `path` is a valid C string for the duration of the call; no
    // mode argument is needed without O_CREAT.
    let fd = check(unsafe { ffi::open(path.as_ptr(), ffi::O_RDWR) })?;
    Ok(owned(fd))
}

pub fn rename_at(old_dir: BorrowedFd<'_>, old: &CStr, new_dir: BorrowedFd<'_>, new: &CStr) -> io::Result<()> {
    // SAFETY: both names are valid C strings and both descriptors are open
    // for the duration of the call.
    check(unsafe { ffi::renameat(old_dir.as_raw_fd(), old.as_ptr(), new_dir.as_raw_fd(), new.as_ptr()) })?;
    Ok(())
}

pub fn unlink_at(dir: BorrowedFd<'_>, name: &CStr, is_dir: bool) -> io::Result<()> {
    let flags = if is_dir { ffi::AT_REMOVEDIR } else { 0 };
    // SAFETY: `name` is a valid C string and `dir` is open for the call.
    check(unsafe { ffi::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags) })?;
    Ok(())
}

pub fn mkdir_at(dir: BorrowedFd<'_>, name: &CStr, mode: u32) -> io::Result<()> {
    // SAFETY: `name` is a valid C string and `dir` is open for the call.
    check(unsafe { ffi::mkdirat(dir.as_raw_fd(), name.as_ptr(), mode) })?;
    Ok(())
}

/// A directory stream (`DIR *`) on its own copy of a directory's file
/// descriptor; reading it moves the offset of the original descriptor too,
/// like `fdopendir()` on the original would.
#[derive(Debug)]
pub struct Dir {
    dir: NonNull<ffi::CDir>,
}

impl Dir {
    pub fn open(fd: BorrowedFd<'_>) -> io::Result<Self> {
        let copy = fd.try_clone_to_owned()?.into_raw_fd();
        // SAFETY: `copy` is an open descriptor we own; on success the stream
        // owns it from now on.
        let dir = unsafe { ffi::fdopendir(copy) };
        match NonNull::new(dir) {
            Some(dir) => Ok(Self { dir }),
            None => {
                let err = io::Error::last_os_error();
                drop(owned(copy));
                Err(err)
            }
        }
    }

    /// The name of the next entry, or `None` at the end of the directory.
    /// The name is valid until the next call (it lives in the stream).
    pub fn next_name(&mut self) -> io::Result<Option<&CStr>> {
        // SAFETY: `__errno_location` returns the calling thread's errno;
        // readdir() reports errors only through errno, so it is reset first.
        unsafe { *ffi::__errno_location() = 0 };
        // SAFETY: `self.dir` is an open stream owned by `self`.
        let ent = unsafe { ffi::readdir(self.dir.as_ptr()) };
        if ent.is_null() {
            let err = io::Error::last_os_error();
            return if err.raw_os_error() == Some(0) { Ok(None) } else { Err(err) };
        }
        // SAFETY: a non-null result points to a dirent inside the stream that
        // stays valid until the next readdir() or closedir() on it, which need
        // `&mut self`; `d_name` is NUL-terminated. No reference to the whole
        // 256-byte array is made: the last record may be shorter than that.
        Ok(Some(unsafe { CStr::from_ptr(std::ptr::addr_of!((*ent).d_name).cast::<std::ffi::c_char>()) }))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        // SAFETY: the stream is open and owned by `self`; it is not used again.
        unsafe { ffi::closedir(self.dir.as_ptr()) };
    }
}
