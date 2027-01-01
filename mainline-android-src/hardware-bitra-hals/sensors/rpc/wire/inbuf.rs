// SPDX-License-Identifier: GPL-3.0-or-later
//! Decoding the input-buffer stream of a call.
//!
//! The stream is, for each buffer: its size as a little-endian 32-bit word;
//! then, if the size is not zero, padding up to the next multiple of 8 bytes
//! of the stream and the data. This is `pack_in_bufs()` of Qualcomm's
//! `listener_buf.h`. (The C hexagonrpcd also skipped padding after a size of
//! zero when more bytes followed, which misreads every buffer after an empty
//! one; see README.md.) Whatever follows the last buffer (the remote
//! processor appends the output sizes there) is ignored.
//!
//! Decoding does not copy: the buffers are [`Span`]s of the stream.

use core::ops::Range;

use crate::bytes;

/// A call has at most this many input (and output) buffers.
pub const MAX_BUFS: usize = 255;

/// No single buffer of a call is larger than this (a call is never larger than
/// the listener's input limit either).
pub const MAX_BUF_SIZE: u32 = 1 << 20;

/// A buffer inside a stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub off: usize,
    pub len: usize,
}

impl Span {
    pub const EMPTY: Self = Self { off: 0, len: 0 };

    /// The bytes of the stream this span covers. Never overflows: a span is
    /// only built from offsets inside a stream.
    pub fn range(self) -> Range<usize> {
        self.off..self.off.saturating_add(self.len)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The stream ends before the last buffer does.
    Incomplete,
    /// A buffer is larger than [`MAX_BUF_SIZE`].
    TooLarge,
    /// More buffers than the span table holds.
    TooMany,
}

/// Round a stream offset up to the next multiple of 8.
pub(crate) fn align8(off: usize) -> Option<usize> {
    Some(off.checked_add(7)? & !7)
}

/// Decode `spans.len()` buffers from `stream` into `spans`.
pub fn decode(stream: &[u8], spans: &mut [Span]) -> Result<(), DecodeError> {
    if spans.len() > MAX_BUFS {
        return Err(DecodeError::TooMany);
    }

    let mut pos = 0;
    for span in spans.iter_mut() {
        let size = bytes::u32_at(stream, pos).ok_or(DecodeError::Incomplete)?;
        pos += 4;
        if size > MAX_BUF_SIZE {
            return Err(DecodeError::TooLarge);
        }
        if size == 0 {
            *span = Span { off: pos, len: 0 };
            continue;
        }
        let off = align8(pos).ok_or(DecodeError::Incomplete)?;
        let end = off
            .checked_add(size as usize)
            .filter(|&end| end <= stream.len())
            .ok_or(DecodeError::Incomplete)?;
        *span = Span { off, len: size as usize };
        pos = end;
    }

    Ok(())
}

/// The decoded input buffers of a call: views into the stream.
///
/// Index 0 is the primary input buffer. The lifetime is that of the stream
/// and the span table, which the listener reuses for every call.
#[derive(Clone, Copy, Debug)]
pub struct InBufs<'a> {
    stream: &'a [u8],
    spans: &'a [Span],
}

impl<'a> InBufs<'a> {
    pub fn new(stream: &'a [u8], spans: &'a [Span]) -> Self {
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
    pub fn get(&self, i: usize) -> Option<&'a [u8]> {
        let span = self.spans.get(i)?;
        self.stream.get(span.range())
    }

    /// The primary input buffer; empty if the call has no input buffers.
    pub fn primary(&self) -> &'a [u8] {
        self.get(0).unwrap_or(&[])
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The vector of the C test suite (tests/test_iobuffer.c): eight buffers
    /// whose sizes start at every offset modulo 8.
    pub(crate) const MISALIGNED: &[u8] = &[
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x12, //
        0x0A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0x02, 0x46, 0x8A, 0xCF, 0x13, 0x57, 0x9B, 0xDF, 0x04, 0x8C, //
        0x03, 0x00, 0x00, 0x00, 0x00, 0x00, b'A', b'B', b'C', //
        0x04, 0x00, 0x00, 0x00, 0x00, b'F', b'a', b's', b't', //
        0x05, 0x00, 0x00, 0x00, b'S', b'l', b'o', b'w', 0, //
        0x06, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, b'f', b'a', b's', b't', b'e', b'r', //
        0x07, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, b'F', b'a', b's', b't', b'R', b'P', b'C', //
        0x02, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, b':', b'D',
    ];

    pub(crate) const MISALIGNED_DECODED: [&[u8]; 8] = [
        &[0x12],
        &[0x02, 0x46, 0x8A, 0xCF, 0x13, 0x57, 0x9B, 0xDF, 0x04, 0x8C],
        b"ABC",
        b"Fast",
        b"Slow\0",
        b"faster",
        b"FastRPC",
        b":D",
    ];

    #[test]
    fn empty_stream_without_buffers() {
        let mut spans = [Span::EMPTY; 0];
        assert_eq!(decode(&[], &mut spans), Ok(()));
    }

    #[test]
    fn misaligned_buffers() {
        let mut spans = [Span::EMPTY; 8];
        decode(MISALIGNED, &mut spans).unwrap();
        let bufs = InBufs::new(MISALIGNED, &spans);
        for (i, want) in MISALIGNED_DECODED.iter().enumerate() {
            assert_eq!(bufs.get(i).unwrap(), *want, "buffer {i}");
        }
        assert_eq!(bufs.get(8), None);
    }

    #[test]
    fn every_truncation_is_incomplete() {
        let mut spans = [Span::EMPTY; 8];
        for len in 0..MISALIGNED.len() {
            assert_eq!(decode(&MISALIGNED[..len], &mut spans), Err(DecodeError::Incomplete), "{len}");
        }
    }

    #[test]
    fn trailing_bytes_are_ignored() {
        let mut stream = std::vec::Vec::from(MISALIGNED);
        stream.extend_from_slice(&[1, 2, 3, 4, 5]);
        let mut spans = [Span::EMPTY; 8];
        assert_eq!(decode(&stream, &mut spans), Ok(()));
    }

    #[test]
    fn empty_buffers_have_no_padding() {
        // size 0 at offset 0, then size 3 at offset 4, padding, data at 8
        let stream = [0, 0, 0, 0, 3, 0, 0, 0, b'a', b'b', b'c'];
        let mut spans = [Span::EMPTY; 2];
        decode(&stream, &mut spans).unwrap();
        let bufs = InBufs::new(&stream, &spans);
        assert_eq!(bufs.get(0).unwrap(), b"");
        assert_eq!(bufs.get(1).unwrap(), b"abc");

        // an empty buffer at the end needs only its size
        let stream = [1, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0];
        decode(&stream, &mut spans).unwrap();
        let bufs = InBufs::new(&stream, &spans);
        assert_eq!(bufs.get(0).unwrap(), &[7]);
        assert_eq!(bufs.get(1).unwrap(), b"");
    }

    #[test]
    fn oversized_buffer_is_refused() {
        let mut stream = [0u8; 16];
        stream[..4].copy_from_slice(&(MAX_BUF_SIZE + 1).to_le_bytes());
        let mut spans = [Span::EMPTY; 1];
        assert_eq!(decode(&stream, &mut spans), Err(DecodeError::TooLarge));
        stream[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&stream, &mut spans), Err(DecodeError::TooLarge));
        // the limit itself is fine as far as the size goes, but the data is missing
        stream[..4].copy_from_slice(&MAX_BUF_SIZE.to_le_bytes());
        assert_eq!(decode(&stream, &mut spans), Err(DecodeError::Incomplete));
    }

    #[test]
    fn too_many_spans() {
        let mut spans = [Span::EMPTY; MAX_BUFS + 1];
        assert_eq!(decode(&[0; 4096], &mut spans), Err(DecodeError::TooMany));
    }
}
