// SPDX-License-Identifier: GPL-3.0-or-later
//! Local interfaces the remote processor calls, and `remotectl`, through which
//! it finds them by name (`localctl.c`).

use hexagonrpc_wire::def::MethodDef;
use hexagonrpc_wire::{InBufs, OutBufs, aee, bytes, methods};

use crate::show::Show;

/// The result of a method: `Err` carries the code reported to the remote
/// processor (outputs are only sent with success).
pub type MethodResult = Result<(), u32>;

/// A local interface.
pub trait Service {
    /// The name the remote processor opens it by.
    fn name(&self) -> &'static str;
    /// The definition of method `id`, if the interface has it.
    fn method(&self, id: u32) -> Option<&'static MethodDef>;
    /// Run method `id`. The buffers have been checked against its definition.
    fn call(&mut self, id: u32, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult;
}

/// What the listener calls into: method definitions and implementations by
/// handle and method number.
pub trait Dispatch {
    fn method(&self, handle: u32, id: u32) -> Option<&'static MethodDef>;
    fn call(&mut self, handle: u32, id: u32, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> u32;
}

/// The interfaces of the daemon by handle: 0 is `remotectl`, the others
/// follow in the order given.
pub struct Interfaces<'s> {
    services: Vec<&'s mut dyn Service>,
}

impl std::fmt::Debug for Interfaces<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entry(&REMOTECTL).entries(self.services.iter().map(|s| s.name())).finish()
    }
}

const REMOTECTL: &str = "remotectl";

/// "Not found" of `remotectl_open`, taken from Android code: -5.
const OPEN_NOT_FOUND: u32 = -5i32 as u32;

impl<'s> Interfaces<'s> {
    pub fn new(services: Vec<&'s mut dyn Service>) -> Self {
        Self { services }
    }

    fn service(&mut self, handle: u32) -> Option<&mut (dyn Service + 's)> {
        let index = (handle as usize).checked_sub(1)?;
        self.services.get_mut(index).map(|s| &mut **s)
    }

    /// The handle of the interface called `name`.
    fn lookup(&self, name: &[u8]) -> Option<u32> {
        if name == REMOTECTL.as_bytes() {
            return Some(0);
        }
        let i = self.services.iter().position(|s| s.name().as_bytes() == name)?;
        u32::try_from(i + 1).ok()
    }

    /// `remotectl_open`: find a local interface for the remote processor. The
    /// interfaces are fixed, so nothing is loaded and the error text is empty.
    fn open(&self, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> MethodResult {
        let name = inp.get(1).ok_or(aee::EBADPARM)?;
        if !bytes::is_cstring(name) {
            return Err(aee::EBADPARM);
        }
        let name = bytes::until_nul(name);
        let (handle, err) = match self.lookup(name) {
            Some(h) => (h, 0),
            None => {
                eprintln!("Could not find local interface {}", Show(name));
                (0, OPEN_NOT_FOUND)
            }
        };
        let prim = out.get_mut(0).ok_or(aee::EBADPARM)?;
        bytes::put_u32(prim, 0, handle).ok_or(aee::EBADPARM)?;
        bytes::put_u32(prim, 4, err).ok_or(aee::EBADPARM)?;
        if err != 0 { Err(err) } else { Ok(()) }
    }

    /// `remotectl_close`: nothing to do, the interfaces are static. (The C
    /// version cleared as many error-text bytes as the handle number said;
    /// the output buffers here are already zero.)
    fn close(&self, out: &mut OutBufs<'_>) -> MethodResult {
        let prim = out.get_mut(0).ok_or(aee::EBADPARM)?;
        bytes::put_u32(prim, 0, 0).ok_or(aee::EBADPARM)
    }
}

impl Dispatch for Interfaces<'_> {
    fn method(&self, handle: u32, id: u32) -> Option<&'static MethodDef> {
        match (handle, id) {
            (0, 0) => Some(&methods::REMOTECTL_OPEN),
            (0, 1) => Some(&methods::REMOTECTL_CLOSE),
            (0, _) => None,
            _ => {
                let index = (handle as usize).checked_sub(1)?;
                self.services.get(index)?.method(id)
            }
        }
    }

    fn call(&mut self, handle: u32, id: u32, inp: &InBufs<'_>, out: &mut OutBufs<'_>) -> u32 {
        let r = match (handle, id) {
            (0, 0) => self.open(inp, out),
            (0, 1) => self.close(out),
            _ => match self.service(handle) {
                Some(s) => s.call(id, inp, out),
                None => Err(aee::EUNSUPPORTED),
            },
        };
        r.err().unwrap_or(aee::SUCCESS)
    }
}
