// SPDX-License-Identifier: GPL-3.0-or-later
//! The FastRPC character device (`include/uapi/misc/fastrpc.h`).

use std::ffi::{c_int, c_ulong, c_void};
use std::io;
use std::mem::size_of;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

use hexagonrpc_wire::Scalars;
use hexagonrpc_wire::client::{Buf, InvokeError};

use crate::ffi;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct InvokeArgs {
    ptr: u64,
    length: u64,
    fd: i32,
    attr: u32,
}

#[repr(C)]
#[derive(Debug)]
struct Invoke {
    handle: u32,
    sc: u32,
    args: u64,
}

#[repr(C)]
#[derive(Debug, Default)]
struct InitCreate {
    filelen: u32,
    filefd: i32,
    attrs: u32,
    siglen: u32,
    file: u64,
}

#[repr(C)]
#[derive(Debug, Default)]
struct AllocDmaBuf {
    fd: i32,
    flags: u32,
    size: u64,
}

#[repr(C)]
#[derive(Debug, Default)]
struct ReqMmap {
    fd: i32,
    flags: u32,
    vaddrin: u64,
    size: u64,
    vaddrout: u64,
}

const fn io(nr: c_ulong) -> c_ulong {
    ((b'R' as c_ulong) << 8) | nr
}

const fn iowr(nr: c_ulong, size: usize) -> c_ulong {
    (3 << 30) | ((size as c_ulong) << 16) | io(nr)
}

const IOCTL_ALLOC_DMA_BUFF: c_ulong = iowr(1, size_of::<AllocDmaBuf>());
const IOCTL_INVOKE: c_ulong = iowr(3, size_of::<Invoke>());
const IOCTL_INIT_ATTACH: c_ulong = io(4);
const IOCTL_INIT_CREATE: c_ulong = iowr(5, size_of::<InitCreate>());
const IOCTL_MMAP: c_ulong = iowr(6, size_of::<ReqMmap>());
const IOCTL_INIT_ATTACH_SNS: c_ulong = io(8);

const EIO: i32 = 5;

/// The daemon's own calls never have more buffers than this.
pub const MAX_INVOKE_BUFS: usize = 16;

fn ioctl_ret(ret: c_int) -> io::Result<c_int> {
    if ret < 0 { Err(io::Error::last_os_error()) } else { Ok(ret) }
}

/// Attach to the remote processor's root protection domain.
pub fn init_attach(dev: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: an ioctl without an argument.
    ioctl_ret(unsafe { ffi::ioctl(dev.as_raw_fd(), IOCTL_INIT_ATTACH, 0 as c_ulong) })?;
    Ok(())
}

/// Attach to the remote processor's sensors protection domain.
pub fn init_attach_sns(dev: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: an ioctl without an argument.
    ioctl_ret(unsafe { ffi::ioctl(dev.as_raw_fd(), IOCTL_INIT_ATTACH_SNS, 0 as c_ulong) })?;
    Ok(())
}

/// Call a remote method. The buffers must match `sc`: `sc.inbufs()` input
/// buffers, then `sc.outbufs()` output buffers, and no handles.
pub fn invoke(dev: BorrowedFd<'_>, handle: u32, sc: Scalars, bufs: &mut [Buf<'_>]) -> Result<(), InvokeError> {
    let n_in = sc.inbufs();
    // The kernel reads as many arguments as `sc` announces and writes into
    // the output ones: they must be exactly the buffers given, in order.
    if sc.has_handles() || bufs.len() != n_in + sc.outbufs() || bufs.len() > MAX_INVOKE_BUFS {
        return Err(InvokeError::Invalid);
    }
    let mut args = [InvokeArgs { fd: -1, ..InvokeArgs::default() }; MAX_INVOKE_BUFS];
    for (i, (buf, arg)) in bufs.iter_mut().zip(args.iter_mut()).enumerate() {
        let (ptr, len) = match buf {
            Buf::In(s) if i < n_in => (s.as_ptr() as u64, s.len()),
            Buf::Out(s) if i >= n_in => (s.as_mut_ptr() as u64, s.len()),
            _ => return Err(InvokeError::Invalid),
        };
        arg.ptr = if len == 0 { 0 } else { ptr };
        arg.length = len as u64;
    }
    let mut inv = Invoke { handle, sc: sc.0, args: args.as_mut_ptr() as u64 };
    // SAFETY: `inv` points to `bufs.len()` argument descriptors, matching
    // `sc`; each describes a live slice of `bufs` that stays borrowed for the
    // call. The kernel reads only the input slices and writes only into the
    // output slices (mutably borrowed), within their lengths.
    let ret = unsafe { ffi::ioctl(dev.as_raw_fd(), IOCTL_INVOKE, &mut inv as *mut Invoke as *mut c_void) };
    match ret {
        0 => Ok(()),
        // The C library turns a failure into -1 with errno set.
        -1 => Err(InvokeError::Os(io::Error::last_os_error().raw_os_error().filter(|&e| e != 0).unwrap_or(EIO))),
        // Any other negative value is a negated errno (not seen in practice).
        r if r < 0 => Err(InvokeError::Os(r.checked_neg().unwrap_or(EIO))),
        r => Err(InvokeError::Remote(r as u32)),
    }
}

/// Allocate a DMA buffer of `size` bytes for the remote processor.
pub fn alloc_dma_buf(dev: BorrowedFd<'_>, size: u64) -> io::Result<OwnedFd> {
    let mut req = AllocDmaBuf { fd: -1, flags: 0, size };
    // SAFETY: `req` is a valid `fastrpc_alloc_dma_buf` for the kernel to fill.
    ioctl_ret(unsafe { ffi::ioctl(dev.as_raw_fd(), IOCTL_ALLOC_DMA_BUFF, &mut req as *mut AllocDmaBuf as *mut c_void) })?;
    if req.fd < 0 {
        return Err(io::Error::from_raw_os_error(9));
    }
    // SAFETY: the kernel returned a new file descriptor that we now own.
    Ok(unsafe { OwnedFd::from_raw_fd(req.fd) })
}

/// Create a new protection domain running `image` (an ELF file), which lies
/// in the DMA buffer `dma`.
pub fn init_create(dev: BorrowedFd<'_>, dma: BorrowedFd<'_>, image: &[u8]) -> io::Result<()> {
    let filelen = u32::try_from(image.len()).map_err(|_| io::Error::from_raw_os_error(22))?;
    let mut req = InitCreate { filelen, filefd: dma.as_raw_fd(), attrs: 0, siglen: 0, file: image.as_ptr() as u64 };
    // SAFETY: `req` describes `image`, which stays borrowed for the call; the
    // kernel only reads `filelen` bytes from it.
    ioctl_ret(unsafe { ffi::ioctl(dev.as_raw_fd(), IOCTL_INIT_CREATE, &mut req as *mut InitCreate as *mut c_void) })?;
    Ok(())
}

/// Ask the kernel to allocate `size` bytes and map them into the remote
/// processor's address space. Returns the remote address.
pub fn req_mmap(dev: BorrowedFd<'_>, flags: u32, size: u64) -> io::Result<u64> {
    let mut req = ReqMmap { fd: -1, flags, vaddrin: 0, size, vaddrout: 0 };
    // SAFETY: `req` is a valid `fastrpc_req_mmap`; with no input address the
    // kernel allocates the memory itself and only fills in `vaddrout`.
    ioctl_ret(unsafe { ffi::ioctl(dev.as_raw_fd(), IOCTL_MMAP, &mut req as *mut ReqMmap as *mut c_void) })?;
    Ok(req.vaddrout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_numbers_match_the_uapi_header() {
        assert_eq!(IOCTL_ALLOC_DMA_BUFF, 0xc010_5201);
        assert_eq!(IOCTL_INVOKE, 0xc010_5203);
        assert_eq!(IOCTL_INIT_ATTACH, 0x5204);
        assert_eq!(IOCTL_INIT_CREATE, 0xc018_5205);
        assert_eq!(IOCTL_MMAP, 0xc020_5206);
        assert_eq!(IOCTL_INIT_ATTACH_SNS, 0x5208);
        assert_eq!(size_of::<InvokeArgs>(), 24);
    }
}
