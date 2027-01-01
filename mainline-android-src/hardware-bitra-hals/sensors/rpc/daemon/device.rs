// SPDX-License-Identifier: GPL-3.0-or-later
//! The FastRPC device as the transport of calls and the mapper of memory.

use std::ffi::CStr;
use std::io;
use std::os::fd::BorrowedFd;

use hexagonrpc_sys::fastrpc;
use hexagonrpc_wire::Scalars;
use hexagonrpc_wire::client::{self, Buf, InvokeError, Invoker};

use crate::apps_mem::Mapper;

/// An open, attached FastRPC device.
#[derive(Clone, Copy, Debug)]
pub struct Device<'d> {
    fd: BorrowedFd<'d>,
}

impl<'d> Device<'d> {
    pub fn new(fd: BorrowedFd<'d>) -> Self {
        Self { fd }
    }
}

impl Invoker for Device<'_> {
    fn invoke(&mut self, handle: u32, sc: Scalars, bufs: &mut [Buf<'_>]) -> Result<(), InvokeError> {
        fastrpc::invoke(self.fd, handle, sc, bufs)
    }
}

impl Mapper for Device<'_> {
    fn map(&mut self, flags: u32, size: u64) -> io::Result<u64> {
        fastrpc::req_mmap(self.fd, flags, size)
    }
}

/// Describe a failed call like libhexagonrpc does.
pub fn describe(e: InvokeError) -> String {
    match e {
        InvokeError::Os(errno) => io::Error::from_raw_os_error(errno).to_string(),
        InvokeError::Remote(code) => hexagonrpc_wire::aee::describe(code).to_string(),
        InvokeError::Invalid => "invalid call".to_string(),
    }
}

/// Register the daemon as the remote processor's default listener: open
/// `adsp_default_listener`, call `register`, close it again.
pub fn register_listener(inv: &mut dyn Invoker) -> Result<(), String> {
    let mut err = [0u8; 256];
    let handle = match client::remotectl_open(inv, b"adsp_default_listener\0", &mut err) {
        Ok((h, 0)) => h,
        Ok((_, _)) => {
            let text = CStr::from_bytes_until_nul(&err).map(CStr::to_string_lossy).unwrap_or_default();
            return Err(format!("Could not open remote interface: {text}"));
        }
        Err(e) => return Err(format!("Could not open remote interface: {}", describe(e))),
    };
    let registered = client::default_listener_register(inv, handle);
    // The error text of close is not needed.
    let _ = client::remotectl_close(inv, handle, &mut []);
    registered.map_err(|_| "Could not register ADSP default listener".to_string())
}
