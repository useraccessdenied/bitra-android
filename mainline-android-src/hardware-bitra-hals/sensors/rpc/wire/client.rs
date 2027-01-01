// SPDX-License-Identifier: GPL-3.0-or-later
//! Calls from the daemon to the remote processor.
//!
//! This is the part of libhexagonrpc's `hexagonrpc()` that the daemon needs:
//! marshalling of methods with flat arguments (words and byte sequences) into
//! FastRPC buffers. The transport is an [`Invoker`]: the FastRPC device in the
//! daemon, a mock remote processor in the tests.

use crate::bytes;
use crate::def::{Arg, MethodDef};
use crate::methods;
use crate::scalars::{EXTENDED_METHOD, Scalars};

/// A buffer of a call. The input buffers come first, then the output buffers.
#[derive(Debug)]
pub enum Buf<'a> {
    In(&'a [u8]),
    Out(&'a mut [u8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvokeError {
    /// The kernel refused the call (an errno value).
    Os(i32),
    /// The remote method failed (an `AEE_*` code or another nonzero result).
    Remote(u32),
    /// The arguments do not match the method definition (a bug in the caller).
    Invalid,
}

/// Something that can call a remote method.
pub trait Invoker {
    /// Call method `sc.method()` of `handle` with `bufs`: `sc.inbufs()` input
    /// buffers followed by `sc.outbufs()` output buffers.
    fn invoke(&mut self, handle: u32, sc: Scalars, bufs: &mut [Buf<'_>]) -> Result<(), InvokeError>;
}

/// An input argument of a call.
#[derive(Clone, Copy, Debug)]
pub enum In<'a> {
    Word32(u32),
    Word64(u64),
    /// A sequence (its element count is its length in bytes divided by the
    /// element size of the definition).
    Seq(&'a [u8]),
}

/// An output argument of a call.
#[derive(Debug)]
pub enum Out<'a> {
    Word32(&'a mut u32),
    Seq(&'a mut [u8]),
}

/// Calls of the daemon have at most this many buffers.
const MAX_CALL_BUFS: usize = 8;
/// ... and at most this many bytes of primary input or output.
const MAX_PRIMARY: usize = 64;

/// A primary (input or output) buffer being filled.
struct Primary {
    buf: [u8; MAX_PRIMARY],
    len: usize,
}

impl Primary {
    fn new() -> Self {
        Self { buf: [0; MAX_PRIMARY], len: 0 }
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), InvokeError> {
        let end = self.len + bytes.len();
        self.buf.get_mut(self.len..end).ok_or(InvokeError::Invalid)?.copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }

    fn reserve(&mut self, n: usize) -> Result<usize, InvokeError> {
        let at = self.len;
        self.push([0; 8].get(..n).ok_or(InvokeError::Invalid)?)?;
        Ok(at)
    }

    fn bytes(&self) -> &[u8] {
        self.buf.get(..self.len).unwrap_or(&[])
    }
}

fn seq_count(len: usize, elem: u32) -> Result<u32, InvokeError> {
    let elem = usize::try_from(elem).map_err(|_| InvokeError::Invalid)?;
    if elem == 0 || len % elem != 0 {
        return Err(InvokeError::Invalid);
    }
    u32::try_from(len / elem).map_err(|_| InvokeError::Invalid)
}

fn take<T>(it: &mut impl Iterator<Item = T>) -> Result<T, InvokeError> {
    it.next().ok_or(InvokeError::Invalid)
}

/// Call `def` on `handle` with the inputs and outputs in argument order.
pub fn call(
    inv: &mut dyn Invoker,
    handle: u32,
    def: &MethodDef,
    ins: &[In<'_>],
    outs: &mut [Out<'_>],
) -> Result<(), InvokeError> {
    let mut prim_in = Primary::new();
    let mut prim_out = Primary::new();
    // Where each output word lands in the primary output, by output index.
    let mut word_at = [usize::MAX; MAX_CALL_BUFS];
    let mut ins_it = ins.iter();
    let mut n_out = 0;

    if def.is_extended() {
        prim_in.push(&def.msg_id.to_le_bytes())?;
    }

    // First pass: the primary buffers (inputs encoded, outputs reserved).
    for arg in def.args {
        match *arg {
            Arg::Word32 => match take(&mut ins_it)? {
                In::Word32(v) => prim_in.push(&v.to_le_bytes())?,
                _ => return Err(InvokeError::Invalid),
            },
            Arg::Word64 => match take(&mut ins_it)? {
                In::Word64(v) => prim_in.push(&v.to_le_bytes())?,
                _ => return Err(InvokeError::Invalid),
            },
            Arg::BlobSeq(d) => match take(&mut ins_it)? {
                In::Seq(s) => prim_in.push(&seq_count(s.len(), d)?.to_le_bytes())?,
                _ => return Err(InvokeError::Invalid),
            },
            Arg::OutBlob(4) => {
                match outs.get(n_out) {
                    Some(Out::Word32(_)) => {}
                    _ => return Err(InvokeError::Invalid),
                }
                *word_at.get_mut(n_out).ok_or(InvokeError::Invalid)? = prim_out.reserve(4)?;
                n_out += 1;
            }
            Arg::OutBlobSeq(d) => {
                match outs.get(n_out) {
                    Some(Out::Seq(s)) => prim_in.push(&seq_count(s.len(), d)?.to_le_bytes())?,
                    _ => return Err(InvokeError::Invalid),
                }
                n_out += 1;
            }
            _ => return Err(InvokeError::Invalid),
        }
    }
    if ins_it.next().is_some() || n_out != outs.len() {
        return Err(InvokeError::Invalid);
    }

    invoke_buffers(inv, handle, def, &prim_in, &mut prim_out, ins, outs)?;

    // Copy the words of the primary output to their destinations.
    for (out, &at) in outs.iter_mut().zip(&word_at) {
        if let Out::Word32(w) = out {
            **w = bytes::u32_at(prim_out.bytes(), at).ok_or(InvokeError::Invalid)?;
        }
    }
    Ok(())
}

/// The buffers of a call in call order.
struct BufList<'a> {
    bufs: [Buf<'a>; MAX_CALL_BUFS],
    n: usize,
}

impl<'a> BufList<'a> {
    fn new() -> Self {
        Self { bufs: [const { Buf::In(&[]) }; MAX_CALL_BUFS], n: 0 }
    }

    fn push(&mut self, buf: Buf<'a>) -> Result<(), InvokeError> {
        *self.bufs.get_mut(self.n).ok_or(InvokeError::Invalid)? = buf;
        self.n += 1;
        Ok(())
    }
}

/// Second pass: lay the buffers out in call order and invoke.
fn invoke_buffers(
    inv: &mut dyn Invoker,
    handle: u32,
    def: &MethodDef,
    prim_in: &Primary,
    prim_out: &mut Primary,
    ins: &[In<'_>],
    outs: &mut [Out<'_>],
) -> Result<(), InvokeError> {
    let mut list = BufList::new();

    if prim_in.len > 0 {
        list.push(Buf::In(prim_in.bytes()))?;
    }
    for i in ins {
        if let In::Seq(s) = i {
            list.push(Buf::In(s))?;
        }
    }
    let n_in = list.n;
    if prim_out.len > 0 {
        let len = prim_out.len;
        list.push(Buf::Out(prim_out.buf.get_mut(..len).ok_or(InvokeError::Invalid)?))?;
    }
    for o in outs.iter_mut() {
        if let Out::Seq(s) = o {
            list.push(Buf::Out(s))?;
        }
    }
    let n_out = list.n - n_in;

    let method = if def.is_extended() { EXTENDED_METHOD } else { def.msg_id };
    let sc = Scalars::make(method, n_in as u32, n_out as u32);
    let n = list.n;
    inv.invoke(handle, sc, list.bufs.get_mut(..n).ok_or(InvokeError::Invalid)?)
}

// ---- the calls of the daemon ---------------------------------------------

/// What `next2` returns: the next call for us.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Next {
    pub rctx: u32,
    pub handle: u32,
    pub sc: Scalars,
    /// The size of the whole input stream (may exceed the buffer given).
    pub inbufs_len: u32,
}

pub fn listener_init2(inv: &mut dyn Invoker) -> Result<(), InvokeError> {
    call(inv, methods::ADSP_LISTENER_HANDLE, &methods::ADSP_LISTENER_INIT2, &[], &mut [])
}

/// Report the result (and outputs) of call `prev_rctx` and wait for the next
/// call, whose input stream starts in `inbufs`.
pub fn listener_next2(
    inv: &mut dyn Invoker,
    prev_rctx: u32,
    prev_result: u32,
    outbufs: &[u8],
    inbufs: &mut [u8],
) -> Result<Next, InvokeError> {
    let (mut rctx, mut handle, mut sc, mut len) = (0, 0, 0, 0);
    call(
        inv,
        methods::ADSP_LISTENER_HANDLE,
        &methods::ADSP_LISTENER_NEXT2,
        &[In::Word32(prev_rctx), In::Word32(prev_result), In::Seq(outbufs)],
        &mut [Out::Word32(&mut rctx), Out::Word32(&mut handle), Out::Word32(&mut sc), Out::Word32(&mut len), Out::Seq(inbufs)],
    )?;
    Ok(Next { rctx, handle, sc: Scalars(sc), inbufs_len: len })
}

/// Fetch the input stream of call `rctx` from `offset` on into `bufs`.
/// Returns the size of the whole stream as the remote processor reports it.
pub fn listener_get_in_bufs2(inv: &mut dyn Invoker, rctx: u32, offset: u32, bufs: &mut [u8]) -> Result<u32, InvokeError> {
    let mut len = 0;
    call(
        inv,
        methods::ADSP_LISTENER_HANDLE,
        &methods::ADSP_LISTENER_GET_IN_BUFS2,
        &[In::Word32(rctx), In::Word32(offset)],
        &mut [Out::Word32(&mut len), Out::Seq(bufs)],
    )?;
    Ok(len)
}

pub fn default_listener_register(inv: &mut dyn Invoker, handle: u32) -> Result<(), InvokeError> {
    call(inv, handle, &methods::ADSP_DEFAULT_LISTENER_REGISTER, &[], &mut [])
}

/// Open the remote interface `name` (with its NUL). On success returns the
/// handle and the remote loader's error number (0 if it worked); a loader
/// error message is left in `err`.
pub fn remotectl_open(inv: &mut dyn Invoker, name: &[u8], err: &mut [u8]) -> Result<(u32, u32), InvokeError> {
    let (mut handle, mut dlerr) = (0, 0);
    call(
        inv,
        methods::REMOTECTL_HANDLE,
        &methods::REMOTECTL_OPEN,
        &[In::Seq(name)],
        &mut [Out::Word32(&mut handle), Out::Seq(err), Out::Word32(&mut dlerr)],
    )?;
    Ok((handle, dlerr))
}

pub fn remotectl_close(inv: &mut dyn Invoker, handle: u32, err: &mut [u8]) -> Result<u32, InvokeError> {
    let mut dlerr = 0;
    call(
        inv,
        methods::REMOTECTL_HANDLE,
        &methods::REMOTECTL_CLOSE,
        &[In::Word32(handle)],
        &mut [Out::Seq(err), Out::Word32(&mut dlerr)],
    )?;
    Ok(dlerr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// Records the last call and answers with fixed outputs.
    #[derive(Default)]
    struct Recorder {
        handle: u32,
        sc: u32,
        ins: Vec<Vec<u8>>,
        out_lens: Vec<usize>,
        answer: Vec<Vec<u8>>,
    }

    impl Invoker for Recorder {
        fn invoke(&mut self, handle: u32, sc: Scalars, bufs: &mut [Buf<'_>]) -> Result<(), InvokeError> {
            self.handle = handle;
            self.sc = sc.0;
            assert_eq!(bufs.len(), sc.inbufs() + sc.outbufs());
            self.ins.clear();
            self.out_lens.clear();
            let mut answers = self.answer.iter();
            for (i, b) in bufs.iter_mut().enumerate() {
                match b {
                    Buf::In(s) => {
                        assert!(i < sc.inbufs());
                        self.ins.push(s.to_vec());
                    }
                    Buf::Out(s) => {
                        assert!(i >= sc.inbufs());
                        self.out_lens.push(s.len());
                        if let Some(a) = answers.next() {
                            s[..a.len()].copy_from_slice(a);
                        }
                    }
                }
            }
            Ok(())
        }
    }

    fn le(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn next2_layout() {
        let mut r = Recorder { answer: std::vec![le(&[7, 1, 0x0102_0300, 300]), std::vec![9; 4]], ..Default::default() };
        let mut inbufs = [0u8; 256];
        let next = listener_next2(&mut r, 5, 0xffff_ffff, b"abc", &mut inbufs).unwrap();
        assert_eq!(r.handle, 3);
        assert_eq!(r.sc, Scalars::make(4, 2, 2).0);
        assert_eq!(r.ins, std::vec![le(&[5, 0xffff_ffff, 3, 256]), b"abc".to_vec()]);
        assert_eq!(r.out_lens, std::vec![16, 256]);
        assert_eq!(next, Next { rctx: 7, handle: 1, sc: Scalars(0x0102_0300), inbufs_len: 300 });
        assert_eq!(&inbufs[..5], &[9, 9, 9, 9, 0]);
    }

    #[test]
    fn get_in_bufs2_layout() {
        let mut r = Recorder { answer: std::vec![le(&[1000])], ..Default::default() };
        let mut rest = [0u8; 744];
        assert_eq!(listener_get_in_bufs2(&mut r, 9, 256, &mut rest), Ok(1000));
        assert_eq!(r.sc, Scalars::make(5, 1, 2).0);
        assert_eq!(r.ins, std::vec![le(&[9, 256, 744])]);
        assert_eq!(r.out_lens, std::vec![4, 744]);
    }

    #[test]
    fn plain_calls() {
        let mut r = Recorder::default();
        listener_init2(&mut r).unwrap();
        assert_eq!((r.handle, r.sc), (3, Scalars::make(3, 0, 0).0));
        assert!(r.ins.is_empty() && r.out_lens.is_empty());
        default_listener_register(&mut r, 42).unwrap();
        assert_eq!((r.handle, r.sc), (42, 0));
    }

    #[test]
    fn remotectl_layout() {
        let mut r = Recorder { answer: std::vec![le(&[12, 0])], ..Default::default() };
        let mut err = [0u8; 256];
        assert_eq!(remotectl_open(&mut r, b"adsp_default_listener\0", &mut err), Ok((12, 0)));
        assert_eq!(r.sc, Scalars::make(0, 2, 2).0);
        assert_eq!(r.ins, std::vec![le(&[22, 256]), b"adsp_default_listener\0".to_vec()]);
        assert_eq!(r.out_lens, std::vec![8, 256]);

        let mut r = Recorder { answer: std::vec![le(&[0])], ..Default::default() };
        assert_eq!(remotectl_close(&mut r, 12, &mut []), Ok(0));
        assert_eq!(r.sc, Scalars::make(1, 1, 2).0);
        assert_eq!(r.ins, std::vec![le(&[12, 0])]);
        assert_eq!(r.out_lens, std::vec![4, 0]);
    }

    #[test]
    fn extended_methods_lead_with_their_number() {
        let mut r = Recorder::default();
        call(&mut r, 1, &methods::APPS_STD_FTRUNC, &[In::Word32(4), In::Word32(10)], &mut []).unwrap();
        assert_eq!(r.sc, Scalars::make(31, 1, 0).0);
        assert_eq!(r.ins, std::vec![le(&[32, 4, 10])]);
    }

    #[test]
    fn mismatched_arguments_are_refused() {
        let mut r = Recorder::default();
        let mut w = 0;
        assert_eq!(
            call(&mut r, 1, &methods::APPS_STD_FFLUSH, &[In::Seq(b"x")], &mut []),
            Err(InvokeError::Invalid)
        );
        assert_eq!(
            call(&mut r, 1, &methods::APPS_STD_FFLUSH, &[In::Word32(1), In::Word32(2)], &mut []),
            Err(InvokeError::Invalid)
        );
        assert_eq!(call(&mut r, 1, &methods::APPS_STD_FFLUSH, &[], &mut []), Err(InvokeError::Invalid));
        assert_eq!(
            call(&mut r, 1, &methods::APPS_STD_FFLUSH, &[In::Word32(1)], &mut [Out::Word32(&mut w)]),
            Err(InvokeError::Invalid)
        );
        // Blob(256) outputs are not supported by the client side
        assert_eq!(
            call(&mut r, 1, &methods::APPS_STD_READDIR, &[In::Word64(1)], &mut [Out::Word32(&mut w)]),
            Err(InvokeError::Invalid)
        );
    }
}
