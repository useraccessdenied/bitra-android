// SPDX-License-Identifier: GPL-3.0-or-later
//! `apps_mem`: memory the remote processor asks the application processor to
//! map for it (`apps_mem.c`). Only pages added to the remote heap are
//! supported, as in the C version.

use std::io;

use hexagonrpc_wire::def::MethodDef;
use hexagonrpc_wire::{InBufs, OutBufs, aee, bytes, methods};

use crate::service::{MethodResult, Service};

pub const REQUEST_MAP64: u32 = 2;

/// Requests for more memory than this are refused (like the output limit of
/// a call; the C version passed any length to the kernel).
pub const MAX_MAP: u64 = 16 << 20;
// ADD_PAGES mappings live until the FastRPC session closes.
const MAX_SESSION: u64 = 64 << 20;

/// `ADSP_MMAP_ADD_PAGES` of `fastrpc.git/src/apps_mem_imp.c`.
const ADSP_MMAP_ADD_PAGES: u32 = 0x1000;

/// Something that maps memory for the remote processor (the FastRPC device).
pub trait Mapper {
    /// Map `size` bytes with `flags`; returns the remote address.
    fn map(&mut self, flags: u32, size: u64) -> io::Result<u64>;
}

#[derive(Debug)]
pub struct AppsMem<M: Mapper> {
    mapper: M,
    mapped: u64,
}

impl<M: Mapper> AppsMem<M> {
    pub fn new(mapper: M) -> Self {
        Self { mapper, mapped: 0 }
    }

    fn request_map64(&mut self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        let prim = inp.primary();
        // heap id, local flags, remote flags, padding, input address, length
        let rflags = bytes::u32_at(prim, 8).ok_or(aee::EBADPARM)?;
        let len = bytes::u64_at(prim, 24).ok_or(aee::EBADPARM)?;
        if rflags & ADSP_MMAP_ADD_PAGES == 0 {
            eprintln!("Unsupported mmap operation: DMA buffer request");
            return Err(aee::EUNSUPPORTED);
        }
        if len == 0 || len > MAX_MAP {
            eprintln!("Refusing to map {len} bytes (limit {MAX_MAP})");
            return Err(aee::EBADPARM);
        }
        let charge = len.next_multiple_of(hexagonrpc_sys::mem::page_size() as u64);
        if charge > MAX_SESSION - self.mapped {
            return Err(aee::ENOMEMORY);
        }
        let vaddr = self.mapper.map(rflags, len).map_err(|e| {
            eprintln!("Memory map failed: {e}");
            // The C version returned the ioctl result: -1.
            u32::MAX
        })?;
        self.mapped += charge;
        let prim = out.get_mut(0).ok_or(aee::EBADPARM)?;
        bytes::put_u64(prim, 0, 0).ok_or(aee::EBADPARM)?;
        bytes::put_u64(prim, 8, vaddr & 0xffff_ffff).ok_or(aee::EBADPARM)
    }
}

impl<M: Mapper> Service for AppsMem<M> {
    fn name(&self) -> &'static str {
        "apps_mem"
    }

    fn method(&self, id: u32) -> Option<&'static MethodDef> {
        (id == REQUEST_MAP64).then_some(&methods::APPS_MEM_REQUEST_MAP64)
    }

    fn call(&mut self, id: u32, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        match id {
            REQUEST_MAP64 => self.request_map64(inp, out),
            _ => Err(aee::EUNSUPPORTED),
        }
    }
}
