// SPDX-License-Identifier: GPL-3.0-or-later
//! Encoding the output-buffer stream of a call.
//!
//! The format is that of the input stream ([`crate::inbuf`]): for each buffer
//! its size, then, for a buffer that is not empty, padding to the next
//! multiple of 8 bytes and the data (`pack_out_bufs()` of Qualcomm's
//! `listener_buf.h`).
//!
//! The listener lays the stream out before it runs a method, and the method
//! writes its results directly into their place in the stream, so nothing is
//! copied afterwards.

use crate::bytes;
use crate::inbuf::{Span, align8};

/// Compute where each buffer of the given sizes goes. Returns the length of
/// the stream, or `None` if it does not fit in memory.
pub fn layout(sizes: &[u32], spans: &mut [Span]) -> Option<usize> {
    let mut pos: usize = 0;
    for (i, &size) in sizes.iter().enumerate() {
        pos = pos.checked_add(4)?;
        let span = spans.get_mut(i)?;
        if size == 0 {
            *span = Span { off: pos, len: 0 };
            continue;
        }
        let off = align8(pos)?;
        let len = usize::try_from(size).ok()?;
        *span = Span { off, len };
        pos = off.checked_add(len)?;
    }
    Some(pos)
}

/// Write the size words of a stream laid out by [`layout`] into `stream`,
/// which must be at least as long as the layout says. The rest of the stream
/// (padding and data) is left as it is.
pub fn write_sizes(sizes: &[u32], stream: &mut [u8]) -> Option<()> {
    let mut pos: usize = 0;
    for &size in sizes {
        bytes::put_u32(stream, pos, size)?;
        pos = pos.checked_add(4)?;
        if size != 0 {
            pos = align8(pos)?.checked_add(usize::try_from(size).ok()?)?;
        }
    }
    Some(())
}

/// Encode whole buffers into `out` (used by tests and the mock remote
/// processor). Returns the stream length.
pub fn encode(bufs: &[&[u8]], out: &mut [u8]) -> Option<usize> {
    let mut pos: usize = 0;
    for buf in bufs {
        let size = u32::try_from(buf.len()).ok()?;
        bytes::put_u32(out, pos, size)?;
        pos = pos.checked_add(4)?;
        if size == 0 {
            continue;
        }
        let off = align8(pos)?;
        out.get_mut(pos..off)?.fill(0);
        let end = off.checked_add(buf.len())?;
        out.get_mut(off..end)?.copy_from_slice(buf);
        pos = end;
    }
    Some(pos)
}

/// The output buffers of a call: disjoint views into the output stream.
///
/// Index 0 is the primary output buffer if the method has one. The lifetime
/// is that of the stream and span table, which the listener reuses.
#[derive(Debug)]
pub struct OutBufs<'a> {
    stream: &'a mut [u8],
    spans: &'a [Span],
}

impl<'a> OutBufs<'a> {
    pub fn new(stream: &'a mut [u8], spans: &'a [Span]) -> Self {
        Self { stream, spans }
    }

    /// The number of buffers.
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Buffer `i`, if the call has it.
    pub fn get_mut(&mut self, i: usize) -> Option<&mut [u8]> {
        let span = *self.spans.get(i)?;
        self.stream.get_mut(span.range())
    }

    /// Buffers `i` and `j` (with `i < j`) at the same time.
    pub fn pair_mut(&mut self, i: usize, j: usize) -> Option<(&mut [u8], &mut [u8])> {
        if i >= j {
            return None;
        }
        let a = *self.spans.get(i)?;
        let b = *self.spans.get(j)?;
        // Spans of a layout are ordered and disjoint, so `a` ends at or
        // before `b` starts; checked anyway, the spans are plain data.
        if a.range().end > b.off {
            return None;
        }
        let (head, tail) = self.stream.split_at_mut_checked(b.off)?;
        Some((head.get_mut(a.range())?, tail.get_mut(..b.len)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inbuf::tests::{MISALIGNED, MISALIGNED_DECODED};
    use crate::inbuf::{self, InBufs};

    #[test]
    fn nothing_to_encode() {
        let mut spans = [Span::EMPTY; 0];
        assert_eq!(layout(&[], &mut spans), Some(0));
        assert_eq!(encode(&[], &mut []), Some(0));
    }

    #[test]
    fn encodes_the_c_test_vector() {
        let mut out = [0xaau8; 128];
        let n = encode(&MISALIGNED_DECODED, &mut out).unwrap();
        assert_eq!(&out[..n], MISALIGNED);
    }

    #[test]
    fn layout_matches_encode() {
        let mut sizes = [0u32; 8];
        for (s, b) in sizes.iter_mut().zip(MISALIGNED_DECODED) {
            *s = b.len() as u32;
        }
        let mut spans = [Span::EMPTY; 8];
        let len = layout(&sizes, &mut spans).unwrap();
        assert_eq!(len, MISALIGNED.len());

        let mut stream = std::vec![0u8; len];
        write_sizes(&sizes, &mut stream).unwrap();
        let mut bufs = OutBufs::new(&mut stream, &spans);
        for (i, want) in MISALIGNED_DECODED.iter().enumerate() {
            bufs.get_mut(i).unwrap().copy_from_slice(want);
        }
        assert_eq!(&stream[..], MISALIGNED);
    }

    #[test]
    fn empty_buffers_round_trip() {
        let bufs: [&[u8]; 5] = [b"", b"abc", b"", b"", b"0123456789"];
        let mut out = [0u8; 64];
        let n = encode(&bufs, &mut out).unwrap();
        // 4 (size 0) + 4 (size 3) + 0 pad + 3 + 4 + 4 + 4 (sizes) + 1 pad + 10
        assert_eq!(n, 4 + 4 + 3 + 4 + 4 + 4 + 1 + 10);
        let mut spans = [Span::EMPTY; 5];
        inbuf::decode(&out[..n], &mut spans).unwrap();
        let dec = InBufs::new(&out[..n], &spans);
        for (i, want) in bufs.iter().enumerate() {
            assert_eq!(dec.get(i).unwrap(), *want);
        }
    }

    #[test]
    fn short_output_is_refused() {
        assert_eq!(encode(&[b"abcdef"], &mut [0u8; 13]), None);
        assert_eq!(write_sizes(&[8], &mut [0u8; 3]), None);
        let mut spans = [Span::EMPTY; 1];
        assert_eq!(layout(&[1, 2], &mut spans), None);
    }

    #[test]
    fn pairs_are_disjoint() {
        let sizes = [8u32, 4, 0, 3];
        let mut spans = [Span::EMPTY; 4];
        let len = layout(&sizes, &mut spans).unwrap();
        let mut stream = std::vec![0u8; len];
        write_sizes(&sizes, &mut stream).unwrap();
        let mut bufs = OutBufs::new(&mut stream, &spans);
        {
            let (a, b) = bufs.pair_mut(0, 3).unwrap();
            assert_eq!((a.len(), b.len()), (8, 3));
            a.fill(1);
            b.fill(2);
        }
        assert!(bufs.pair_mut(1, 1).is_none());
        assert!(bufs.pair_mut(3, 1).is_none());
        assert!(bufs.pair_mut(0, 4).is_none());
        assert_eq!(bufs.get_mut(2).unwrap().len(), 0);
        let mut spans2 = [Span::EMPTY; 4];
        inbuf::decode(&stream, &mut spans2).unwrap();
        assert_eq!(spans2, spans);
        let dec = InBufs::new(&stream, &spans2);
        assert_eq!(dec.get(0).unwrap(), &[1; 8]);
        assert_eq!(dec.get(3).unwrap(), &[2; 3]);
    }

    #[test]
    fn overlapping_spans_are_refused() {
        let mut stream = [0u8; 32];
        let spans = [Span { off: 0, len: 16 }, Span { off: 8, len: 8 }];
        let mut bufs = OutBufs::new(&mut stream, &spans);
        assert!(bufs.pair_mut(0, 1).is_none());
    }
}
