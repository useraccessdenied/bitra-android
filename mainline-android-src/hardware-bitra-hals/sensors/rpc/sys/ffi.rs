// SPDX-License-Identifier: GPL-3.0-or-later
//! Declarations of the C library functions used, and their constants.

use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub(crate) const O_RDONLY: c_int = 0;
pub(crate) const O_WRONLY: c_int = 1;
pub(crate) const O_RDWR: c_int = 2;
pub(crate) const O_CREAT: c_int = 0o100;
pub(crate) const O_EXCL: c_int = 0o200;
pub(crate) const O_TRUNC: c_int = 0o1000;
pub(crate) const O_APPEND: c_int = 0o2000;
pub(crate) const O_CLOEXEC: c_int = 0o2000000;
#[cfg(target_arch = "x86_64")]
pub(crate) const O_DIRECTORY: c_int = 0o200000;
#[cfg(target_arch = "x86_64")]
pub(crate) const O_NOFOLLOW: c_int = 0o400000;
#[cfg(target_arch = "aarch64")]
pub(crate) const O_DIRECTORY: c_int = 0o40000;
#[cfg(target_arch = "aarch64")]
pub(crate) const O_NOFOLLOW: c_int = 0o100000;

pub(crate) const AT_REMOVEDIR: c_int = 0x200;

pub(crate) const PROT_READ: c_int = 1;
pub(crate) const PROT_WRITE: c_int = 2;
pub(crate) const MAP_SHARED: c_int = 1;
pub(crate) const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

#[cfg(target_os = "android")]
pub(crate) const SC_PAGESIZE: c_int = 0x27;
#[cfg(not(target_os = "android"))]
pub(crate) const SC_PAGESIZE: c_int = 30;
pub(crate) const SIGTERM: c_int = 15;

/// `DIR` of the C library (opaque).
#[repr(C)]
pub(crate) struct CDir {
    _private: [u8; 0],
}

/// `struct dirent` of glibc and musl on 64-bit Linux.
#[repr(C)]
pub(crate) struct Dirent {
    pub(crate) d_ino: u64,
    pub(crate) d_off: i64,
    pub(crate) d_reclen: u16,
    pub(crate) d_type: u8,
    pub(crate) d_name: [c_char; 256],
}

unsafe extern "C" {
    pub(crate) fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    pub(crate) fn openat(dirfd: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
    pub(crate) fn renameat(olddirfd: c_int, oldpath: *const c_char, newdirfd: c_int, newpath: *const c_char) -> c_int;
    pub(crate) fn unlinkat(dirfd: c_int, path: *const c_char, flags: c_int) -> c_int;
    pub(crate) fn mkdirat(dirfd: c_int, path: *const c_char, mode: c_uint) -> c_int;
    pub(crate) fn fdopendir(fd: c_int) -> *mut CDir;
    pub(crate) fn readdir(dir: *mut CDir) -> *mut Dirent;
    pub(crate) fn closedir(dir: *mut CDir) -> c_int;
    #[cfg_attr(target_os = "android", link_name = "__errno")]
    pub(crate) fn __errno_location() -> *mut c_int;
    // glibc declares the request `unsigned long`, musl `int`; every FastRPC
    // request number fits in 32 bits and travels in a register on x86_64 and
    // arm64, so this declaration works with both.
    pub(crate) fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    pub(crate) fn mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void;
    pub(crate) fn munmap(addr: *mut c_void, len: usize) -> c_int;
    pub(crate) fn kill(pid: c_int, sig: c_int) -> c_int;
    pub(crate) fn sysconf(name: c_int) -> c_long;
}
