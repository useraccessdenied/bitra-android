// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared memory mappings (of DMA buffers).

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::ptr::NonNull;

use crate::ffi;

/// The page size of the system.
pub fn page_size() -> usize {
    // SAFETY: sysconf() has no preconditions.
    let n = unsafe { ffi::sysconf(ffi::SC_PAGESIZE) };
    usize::try_from(n).ok().filter(|&n| n > 0).unwrap_or(4096)
}

/// A writable shared mapping of a file, unmapped when dropped.
#[derive(Debug)]
pub struct Mapping {
    ptr: NonNull<u8>,
    len: usize,
}

impl Mapping {
    /// Map the first `len` bytes of `fd` for reading and writing (the C version
    /// mapped write-only; a Rust slice must be readable).
    pub fn shared_writable(fd: BorrowedFd<'_>, len: usize) -> io::Result<Self> {
        if len == 0 {
            return Err(io::Error::from_raw_os_error(22));
        }
        // SAFETY: a new mapping chosen by the kernel; nothing else is affected.
        let ptr = unsafe { ffi::mmap(std::ptr::null_mut(), len, ffi::PROT_READ | ffi::PROT_WRITE, ffi::MAP_SHARED, fd.as_raw_fd(), 0) };
        if ptr == ffi::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let ptr = NonNull::new(ptr.cast::<u8>()).ok_or_else(|| io::Error::from_raw_os_error(12))?;
        Ok(Self { ptr, len })
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: the mapping is `len` writable bytes owned by `self` for its
        // whole life, and `&mut self` makes this the only view of it.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: the mapping was made by `shared_writable` with this length
        // and no slice of it outlives `self`.
        unsafe { ffi::munmap(self.ptr.as_ptr().cast(), self.len) };
    }
}
