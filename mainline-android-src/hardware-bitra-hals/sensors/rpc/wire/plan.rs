// SPDX-License-Identifier: GPL-3.0-or-later
//! Checking a call against its method definition and sizing its outputs.
//!
//! This is `count_sizes4()` and `alloc_outbufs4()` of the C listener in one
//! pass. Every count and size comes from the remote processor, so each one is
//! checked against the buffers that actually arrived before it is used, and
//! the sizes are computed without overflow.

use crate::bytes;
use crate::def::{Arg, InnerArg, MethodDef};
use crate::inbuf::InBufs;

/// The output stream of one call is never larger than this.
pub const MAX_OUTPUT: u64 = 16 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// The buffers do not match the method definition.
    BadArgs,
    /// The outputs would be larger than [`MAX_OUTPUT`].
    TooLarge,
}

type Result<T> = core::result::Result<T, PlanError>;

/// A read position in an input buffer.
struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn skip(&mut self, n: u32) -> Result<()> {
        let end = self.pos.checked_add(n as usize).filter(|&e| e <= self.buf.len());
        self.pos = end.ok_or(PlanError::BadArgs)?;
        Ok(())
    }

    fn count(&mut self) -> Result<u32> {
        let v = bytes::u32_at(self.buf, self.pos).ok_or(PlanError::BadArgs)?;
        self.pos += 4;
        Ok(v)
    }
}

/// The input buffers after the primary one, taken in order.
struct InSeqs<'a, 'b> {
    bufs: &'b InBufs<'a>,
    next: usize,
}

impl<'a> InSeqs<'a, '_> {
    fn take(&mut self) -> Result<&'a [u8]> {
        let buf = self.bufs.get(self.next).ok_or(PlanError::BadArgs)?;
        self.next += 1;
        Ok(buf)
    }
}

/// The output sizes being computed, in output-buffer order.
struct OutSizes<'s> {
    sizes: &'s mut [u32],
    next: usize,
}

impl OutSizes<'_> {
    fn reserve(&mut self) -> Result<usize> {
        if self.next >= self.sizes.len() {
            return Err(PlanError::BadArgs);
        }
        self.next += 1;
        Ok(self.next - 1)
    }

    fn set(&mut self, slot: usize, size: u64) -> Result<()> {
        let size = u32::try_from(size).map_err(|_| PlanError::TooLarge)?;
        *self.sizes.get_mut(slot).ok_or(PlanError::BadArgs)? = size;
        Ok(())
    }

    fn push(&mut self, size: u64) -> Result<()> {
        let slot = self.reserve()?;
        self.set(slot, size)
    }
}

fn seq_size(count: u32, elem: u32) -> u64 {
    u64::from(count) * u64::from(elem)
}

fn inner_of(def: &MethodDef, index: usize) -> Result<&'static [InnerArg]> {
    def.inner(index).ok_or(PlanError::BadArgs)
}

/// An instance of an inner type on the input side: its fixed-size fields at
/// the cursor, each of its sequences in an input buffer of its own.
fn in_type(ty: &[InnerArg], cur: &mut Cursor<'_>, seqs: &mut InSeqs<'_, '_>) -> Result<()> {
    for field in ty {
        match *field {
            InnerArg::Blob(d) => cur.skip(d)?,
            InnerArg::BlobSeq(d) => {
                let count = cur.count()?;
                if seqs.take()?.len() as u64 != seq_size(count, d) {
                    return Err(PlanError::BadArgs);
                }
            }
        }
    }
    Ok(())
}

/// An instance of an inner type on the output side: its fixed-size fields
/// add to `fixed`, each of its sequences takes an output buffer (the element
/// count is at the input cursor).
fn out_type(ty: &[InnerArg], cur: &mut Cursor<'_>, outs: &mut OutSizes<'_>, fixed: &mut u64) -> Result<()> {
    for field in ty {
        match *field {
            InnerArg::Blob(d) => *fixed += u64::from(d),
            InnerArg::BlobSeq(d) => {
                let count = cur.count()?;
                outs.push(seq_size(count, d))?;
            }
        }
    }
    Ok(())
}

fn has_seq(ty: &[InnerArg]) -> bool {
    ty.iter().any(|f| matches!(f, InnerArg::BlobSeq(_)))
}

fn fixed_size(ty: &[InnerArg]) -> u64 {
    ty.iter()
        .map(|f| match *f {
            InnerArg::Blob(d) => u64::from(d),
            InnerArg::BlobSeq(_) => 0,
        })
        .sum()
}

/// A sequence of inner-type instances on the input side, laid out one after
/// the other in an input buffer of its own.
fn in_type_seq(ty: &[InnerArg], count: u32, seqs: &mut InSeqs<'_, '_>) -> Result<()> {
    let mut cur = Cursor::new(seqs.take()?);
    // An instance that has no data repeats the same (empty) check: once is enough.
    let count = if has_seq(ty) || fixed_size(ty) > 0 { count } else { count.min(1) };
    // Every round consumes input bytes or an input buffer, so a count larger
    // than what arrived fails within at most 1 MiB of rounds.
    for _ in 0..count {
        in_type(ty, &mut cur, seqs)?;
    }
    Ok(())
}

/// A sequence of inner-type instances on the output side: one output buffer
/// for the fixed-size parts of all instances, then one per sequence field of
/// each instance. The sequence counts are in an input buffer of their own.
fn out_type_seq(ty: &[InnerArg], count: u32, seqs: &mut InSeqs<'_, '_>, outs: &mut OutSizes<'_>) -> Result<()> {
    let mut cur = Cursor::new(seqs.take()?);
    let slot = outs.reserve()?;
    let mut fixed = 0;
    if has_seq(ty) {
        // Every round takes an output buffer, so this ends after at most 255.
        for _ in 0..count {
            out_type(ty, &mut cur, outs, &mut fixed)?;
        }
    } else {
        fixed = u64::from(count) * fixed_size(ty);
    }
    outs.set(slot, fixed)
}

/// Check the input buffers of a call to `def` and compute the size of each of
/// its output buffers into `out_sizes`, which has one entry per output buffer
/// the call declares (all zero on entry). Buffers the call declares beyond
/// what the method uses stay empty.
pub fn plan(def: &MethodDef, inbufs: &InBufs<'_>, out_sizes: &mut [u32]) -> Result<()> {
    let mut cur = Cursor::new(inbufs.primary());
    let mut seqs = InSeqs { bufs: inbufs, next: 1 };
    let mut outs = OutSizes { sizes: out_sizes, next: 0 };
    let mut primary_out = 0u64;

    if def.is_extended() {
        cur.skip(4)?;
    }
    // The primary output comes first, before all output sequences.
    let primary_slot = if def.has_primary_output() { Some(outs.reserve()?) } else { None };

    for arg in def.args {
        match *arg {
            Arg::Word32 => cur.skip(4)?,
            Arg::Word64 => cur.skip(8)?,
            Arg::Blob(d) => cur.skip(d)?,
            Arg::Type(t) => in_type(inner_of(def, t)?, &mut cur, &mut seqs)?,
            Arg::BlobSeq(d) => {
                let count = cur.count()?;
                if seqs.take()?.len() as u64 != seq_size(count, d) {
                    return Err(PlanError::BadArgs);
                }
            }
            Arg::TypeSeq(t) => {
                let count = cur.count()?;
                in_type_seq(inner_of(def, t)?, count, &mut seqs)?;
            }
            Arg::OutBlob(d) => primary_out += u64::from(d),
            Arg::OutType(t) => out_type(inner_of(def, t)?, &mut cur, &mut outs, &mut primary_out)?,
            Arg::OutBlobSeq(d) => {
                let count = cur.count()?;
                outs.push(seq_size(count, d))?;
            }
            Arg::OutTypeSeq(t) => {
                let count = cur.count()?;
                out_type_seq(inner_of(def, t)?, count, &mut seqs, &mut outs)?;
            }
        }
    }

    if let Some(slot) = primary_slot {
        outs.set(slot, primary_out)?;
    }

    let total: u64 = outs.sizes.iter().map(|&s| u64::from(s)).sum();
    if total > MAX_OUTPUT {
        return Err(PlanError::TooLarge);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inbuf::{self, Span};
    use crate::methods;
    use crate::outbuf;
    use std::vec::Vec;

    /// Encode the buffers and decode them again, as the listener would see them.
    fn with_inbufs<R>(bufs: &[&[u8]], f: impl FnOnce(&InBufs<'_>) -> R) -> R {
        let mut stream = std::vec![0u8; 64 + bufs.iter().map(|b| b.len() + 16).sum::<usize>()];
        let n = outbuf::encode(bufs, &mut stream).unwrap();
        let mut spans = std::vec![Span::EMPTY; bufs.len()];
        inbuf::decode(&stream[..n], &mut spans).unwrap();
        f(&InBufs::new(&stream[..n], &spans))
    }

    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn plan_of(def: &MethodDef, bufs: &[&[u8]], n_out: usize) -> Result<Vec<u32>> {
        with_inbufs(bufs, |ib| {
            let mut sizes = std::vec![0u32; n_out];
            plan(def, ib, &mut sizes).map(|()| sizes)
        })
    }

    #[test]
    fn fread_sizes_its_output_from_the_request() {
        let prim = words(&[3, 100]);
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim], 2), Ok(std::vec![8, 100]));
        // more output buffers than needed stay empty
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim], 4), Ok(std::vec![8, 100, 0, 0]));
        // fewer are refused (the primary output alone is not enough)
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim], 1), Err(PlanError::BadArgs));
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim], 0), Err(PlanError::BadArgs));
        // a short primary input
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim[..7]], 2), Err(PlanError::BadArgs));
        // no input at all
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[], 2), Err(PlanError::BadArgs));
    }

    #[test]
    fn sequences_must_match_their_counts() {
        let prim = words(&[1, 5]);
        assert_eq!(plan_of(&methods::APPS_STD_FWRITE, &[&prim, b"hello"], 1), Ok(std::vec![8]));
        assert_eq!(plan_of(&methods::APPS_STD_FWRITE, &[&prim, b"hell"], 1), Err(PlanError::BadArgs));
        assert_eq!(plan_of(&methods::APPS_STD_FWRITE, &[&prim], 1), Err(PlanError::BadArgs));
        let prim = words(&[1, u32::MAX]);
        assert_eq!(plan_of(&methods::APPS_STD_FWRITE, &[&prim, b"hello"], 1), Err(PlanError::BadArgs));
    }

    #[test]
    fn extended_methods_skip_the_method_word() {
        let prim = words(&[31, 4]);
        assert_eq!(plan_of(&methods::APPS_STD_STAT, &[&prim, b"abc\0"], 1), Ok(std::vec![96]));
        // without the method word the count is missing
        let prim = words(&[4]);
        assert_eq!(plan_of(&methods::APPS_STD_STAT, &[&prim, b"abc\0"], 1), Err(PlanError::BadArgs));
    }

    #[test]
    fn huge_outputs_are_refused() {
        let prim = words(&[3, u32::MAX]);
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim], 2), Err(PlanError::TooLarge));
        let prim = words(&[3, (MAX_OUTPUT as u32) - 8]);
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim], 2), Ok(std::vec![8, MAX_OUTPUT as u32 - 8]));
        let prim = words(&[3, (MAX_OUTPUT as u32) - 7]);
        assert_eq!(plan_of(&methods::APPS_STD_FREAD, &[&prim], 2), Err(PlanError::TooLarge));
    }

    // Inner types are not used by any interface of the daemon, but the codec
    // supports them like the C one does.
    static POINT: [InnerArg; 2] = [InnerArg::Blob(8), InnerArg::BlobSeq(2)];
    static EMPTY: [InnerArg; 1] = [InnerArg::Blob(0)];
    static TYPES: [&[InnerArg]; 2] = [&POINT, &EMPTY];
    static IN_TYPE: MethodDef = MethodDef {
        msg_id: 1,
        args: &[Arg::Type(0), Arg::TypeSeq(0), Arg::TypeSeq(1)],
        inner_types: &TYPES,
    };
    static OUT_TYPE: MethodDef = MethodDef {
        msg_id: 1,
        args: &[Arg::OutType(0), Arg::OutTypeSeq(0), Arg::OutTypeSeq(1)],
        inner_types: &TYPES,
    };
    static BAD_INDEX: MethodDef = MethodDef { msg_id: 1, args: &[Arg::Type(7)], inner_types: &TYPES };

    #[test]
    fn inner_types_in() {
        // Type(0): 8 bytes + count 1 (seq of 2 bytes in buffer 1)
        // TypeSeq(0): count 2, instances in buffer 2, their seqs in buffers 3, 4
        // TypeSeq(1): a huge count of empty instances
        let mut prim = std::vec![0u8; 8];
        prim.extend(words(&[1, 2, u32::MAX]));
        let mut inst = std::vec![0u8; 8];
        inst.extend(words(&[0]));
        inst.extend(std::vec![0u8; 8]);
        inst.extend(words(&[2]));
        let bufs: [&[u8]; 6] = [&prim, b"ab", &inst, b"", b"wxyz", b""];
        assert_eq!(plan_of(&IN_TYPE, &bufs, 0), Ok(std::vec![]));
        // one instance short
        let bufs: [&[u8]; 6] = [&prim, b"ab", &inst[..12], b"", b"wxyz", b""];
        assert_eq!(plan_of(&IN_TYPE, &bufs, 0), Err(PlanError::BadArgs));
        assert_eq!(plan_of(&BAD_INDEX, &[&[0u8; 64]], 0), Err(PlanError::BadArgs));
    }

    #[test]
    fn inner_types_out() {
        // OutType(0): 8 bytes into the primary output, a seq of count 3 (x2 bytes)
        // OutTypeSeq(0): count 2, the seq counts in buffer 1
        // OutTypeSeq(1): count 5 of empty instances
        let prim = words(&[3, 2, 5]);
        let counts = words(&[1, 4]);
        let bufs: [&[u8]; 3] = [&prim, &counts, b""];
        // primary (8), the OutType seq (6), the OutTypeSeq(0) fixed parts (16)
        // and its two seqs (2, 8), the OutTypeSeq(1) buffer (0)
        assert_eq!(plan_of(&OUT_TYPE, &bufs, 6), Ok(std::vec![8, 6, 16, 2, 8, 0]));
        assert_eq!(plan_of(&OUT_TYPE, &bufs, 5), Err(PlanError::BadArgs));
        // the count says 2, but only one count follows
        let bufs: [&[u8]; 3] = [&prim, &counts[..4], b""];
        assert_eq!(plan_of(&OUT_TYPE, &bufs, 6), Err(PlanError::BadArgs));
        // a count that asks for more output buffers than declared ends early
        let prim = words(&[3, u32::MAX, 5]);
        let bufs: [&[u8]; 3] = [&prim, &[0u8; 4096], b""];
        assert_eq!(plan_of(&OUT_TYPE, &bufs, 255), Err(PlanError::BadArgs));
    }
}
