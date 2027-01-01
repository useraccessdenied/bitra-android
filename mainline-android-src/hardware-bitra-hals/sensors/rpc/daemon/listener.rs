// SPDX-License-Identifier: GPL-3.0-or-later
//! The reverse-tunnel loop (`listener.c`).
//!
//! `next2` reports the result of the previous call and returns the next one.
//! Its input stream arrives in the first 256 bytes of a reusable buffer; if
//! it is larger (up to 1 MiB), the rest is fetched with `get_in_bufs2`. The
//! stream is decoded in place into a table of spans, the call is checked
//! against its method definition, the output stream is laid out in a second
//! reusable buffer, and the method writes its results directly into it.
//! After the first calls, a call allocates nothing.
//!
//! A call that cannot be served (unknown handle or method, malformed or too
//! large) is answered with an error and the loop goes on; only a failure of
//! `next2` itself (the device) ends it.

use hexagonrpc_wire::client::{self, InvokeError, Invoker, Next};
use hexagonrpc_wire::inbuf::{self, MAX_BUFS};
use hexagonrpc_wire::plan::{self, PlanError};
use hexagonrpc_wire::scalars::{EXTENDED_METHOD, MAX_DIRECT_METHOD};
use hexagonrpc_wire::{InBufs, OutBufs, Scalars, Span, aee, bytes, outbuf};

use crate::service::Dispatch;

/// The part of a call's input that comes with `next2`.
pub const FIRST_INBUFS: usize = 256;

/// Calls with more input than this are refused. The cap keeps a broken or
/// hostile remote processor from making the daemon allocate whatever it
/// announces; the files the remote processor reads and writes are small.
pub const MAX_INBUFS: u32 = 1 << 20;

/// Output buffers larger than this are released after they were sent.
const KEEP_OUTPUT: usize = 1 << 20;

/// The result reported before the first call.
const NO_RESULT: u32 = 0xffff_ffff;

/// Why the loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fatal {
    Init(InvokeError),
    Next(InvokeError),
}

/// The reusable state of the loop.
pub struct Listener {
    inbuf: Vec<u8>,
    outbuf: Vec<u8>,
    in_spans: [Span; MAX_BUFS],
    out_spans: [Span; MAX_BUFS],
    out_sizes: [u32; MAX_BUFS],
}

impl std::fmt::Debug for Listener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Listener")
            .field("inbuf_capacity", &self.inbuf.capacity())
            .field("outbuf_capacity", &self.outbuf.capacity())
            .finish()
    }
}

impl Default for Listener {
    fn default() -> Self {
        Self::new()
    }
}

/// A decoded call.
struct Call {
    handle: u32,
    sc: Scalars,
}

impl Listener {
    pub fn new() -> Self {
        Self {
            inbuf: vec![0; FIRST_INBUFS],
            outbuf: Vec::new(),
            in_spans: [Span::EMPTY; MAX_BUFS],
            out_spans: [Span::EMPTY; MAX_BUFS],
            out_sizes: [0; MAX_BUFS],
        }
    }

    /// Serve calls until the device fails.
    pub fn run(&mut self, inv: &mut dyn Invoker, ifaces: &mut dyn Dispatch) -> Fatal {
        if let Err(e) = client::listener_init2(inv) {
            eprintln!("Could not initialize the listener: {e:?}");
            return Fatal::Init(e);
        }

        let mut result = NO_RESULT;
        let mut rctx = 0;
        let mut out_len = 0;
        loop {
            // Outputs only go with a successful result.
            let sent = if result == aee::SUCCESS { out_len } else { 0 };
            let next = match self.next(inv, rctx, result, sent) {
                Ok(n) => n,
                // Like Qualcomm's listener_android.c: an interrupted wait is
                // retried without a context (the old one may be gone, e.g.
                // after the remote process moved), with no result to report.
                Err(InvokeError::Remote(aee::EINTERRUPTED)) => {
                    eprintln!("FastRPC wait interrupted, retrying");
                    rctx = 0;
                    result = NO_RESULT;
                    out_len = 0;
                    continue;
                }
                Err(e) => {
                    eprintln!("Could not fetch next FastRPC message: {e:?}");
                    return Fatal::Next(e);
                }
            };
            rctx = next.rctx;
            out_len = 0;

            result = match self.receive(inv, &next) {
                Ok(()) => self.invoke(ifaces, &Call { handle: next.handle, sc: next.sc }, &mut out_len),
                Err(code) => code,
            };
        }
    }

    /// Send the previous result with `sent` bytes of output, get the next call.
    fn next(&mut self, inv: &mut dyn Invoker, rctx: u32, result: u32, sent: usize) -> Result<Next, InvokeError> {
        self.inbuf.truncate(FIRST_INBUFS);
        let outputs = self.outbuf.get(..sent).unwrap_or(&[]);
        let first = self.inbuf.get_mut(..FIRST_INBUFS).unwrap_or(&mut []);
        let next = client::listener_next2(inv, rctx, result, outputs, first);
        if self.outbuf.capacity() > KEEP_OUTPUT {
            self.outbuf = Vec::new();
        }
        next
    }

    /// Fetch the rest of the input stream if needed and decode it.
    fn receive(&mut self, inv: &mut dyn Invoker, next: &Next) -> Result<(), u32> {
        let total = next.inbufs_len as usize;
        if total > FIRST_INBUFS {
            self.fetch_rest(inv, next.rctx, next.inbufs_len)?;
        }
        let stream = self.inbuf.get(..total).ok_or(aee::EBADPARM)?;
        let spans = self.in_spans.get_mut(..next.sc.inbufs()).ok_or(aee::EBADPARM)?;
        inbuf::decode(stream, spans).map_err(|e| {
            eprintln!("Could not decode the input buffers: {e:?}");
            aee::EBADPARM
        })
    }

    fn fetch_rest(&mut self, inv: &mut dyn Invoker, rctx: u32, total: u32) -> Result<(), u32> {
        if total > MAX_INBUFS {
            eprintln!("Refusing {total} bytes of input buffers (limit {MAX_INBUFS})");
            return Err(aee::EBADPARM);
        }
        // The first part is already here (and zeroes follow it).
        self.inbuf.resize(total as usize, 0);
        let rest = self.inbuf.get_mut(FIRST_INBUFS..).ok_or(aee::EBADPARM)?;
        let reported = client::listener_get_in_bufs2(inv, rctx, FIRST_INBUFS as u32, rest).map_err(|e| {
            eprintln!("Could not fetch the rest of the input buffers: {e:?}");
            aee::EFAILED
        })?;
        if reported > total {
            eprintln!("Input buffer size changed from {total} to {reported}");
            return Err(aee::EBADPARM);
        }
        Ok(())
    }

    /// Check the decoded call, lay out its outputs and run it. Returns the
    /// result; `out_len` is the length of the output stream.
    fn invoke(&mut self, ifaces: &mut dyn Dispatch, call: &Call, out_len: &mut usize) -> u32 {
        let Self { inbuf, outbuf, in_spans, out_spans, out_sizes } = self;
        let sc = call.sc;
        let inp = InBufs::new(inbuf, in_spans.get(..sc.inbufs()).unwrap_or(&[]));

        let method = match method_of(&inp, sc) {
            Ok(m) => m,
            Err(code) => return code,
        };
        if sc.has_handles() {
            eprintln!("Handles are not supported, but got {} in, {} out", sc.in_handles(), sc.out_handles());
            return aee::EBADPARM;
        }
        let Some(def) = ifaces.method(call.handle, method) else {
            eprintln!("Unsupported method: {method} of handle {} ({:08x})", call.handle, sc.0);
            return aee::EUNSUPPORTED;
        };

        let n_out = sc.outbufs();
        let (Some(sizes), Some(spans)) = (out_sizes.get_mut(..n_out), out_spans.get_mut(..n_out)) else {
            return aee::EBADPARM;
        };
        sizes.fill(0);
        match plan::plan(def, &inp, sizes) {
            Ok(()) => {}
            Err(PlanError::BadArgs) => {
                eprintln!("Method {method} invoked with arguments that do not match its definition");
                return aee::EBADPARM;
            }
            Err(PlanError::TooLarge) => {
                eprintln!("Method {method} asked for too much output");
                return aee::ENOMEMORY;
            }
        }
        let Some(len) = outbuf::layout(sizes, spans) else { return aee::ENOMEMORY };
        outbuf.clear();
        outbuf.resize(len, 0);
        if outbuf::write_sizes(sizes, outbuf).is_none() {
            return aee::ENOMEMORY;
        }
        *out_len = len;

        let mut out = OutBufs::new(outbuf, spans);
        ifaces.call(call.handle, method, &inp, &mut out)
    }
}

/// The method number of a call: in the scalars, or for numbers above 30 the
/// first word of the primary input.
fn method_of(inp: &InBufs<'_>, sc: Scalars) -> Result<u32, u32> {
    if sc.method() != EXTENDED_METHOD {
        return Ok(sc.method());
    }
    if inp.is_empty() {
        eprintln!("Expected extended method ID, but got none");
        return Err(aee::EBADPARM);
    }
    match bytes::u32_at(inp.primary(), 0) {
        Some(m) if m > MAX_DIRECT_METHOD => Ok(m),
        Some(m) => {
            eprintln!("Extended method ID {m} is not above {MAX_DIRECT_METHOD}");
            Err(aee::EBADPARM)
        }
        None => {
            eprintln!("Expected extended method ID, but got none");
            Err(aee::EBADPARM)
        }
    }
}
