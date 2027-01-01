// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounds-checked little-endian access to byte buffers.
//!
//! Buffers from the remote processor have no alignment guarantee, so fields
//! are read and written byte-wise, never through typed pointers.

fn field<const N: usize>(buf: &[u8], off: usize) -> Option<[u8; N]> {
    let end = off.checked_add(N)?;
    buf.get(off..end)?.try_into().ok()
}

fn field_mut<const N: usize>(buf: &mut [u8], off: usize) -> Option<&mut [u8; N]> {
    let end = off.checked_add(N)?;
    buf.get_mut(off..end)?.try_into().ok()
}

/// The 32-bit word at `off`, if the buffer holds it.
pub fn u32_at(buf: &[u8], off: usize) -> Option<u32> {
    field(buf, off).map(u32::from_le_bytes)
}

/// The 64-bit word at `off`, if the buffer holds it.
pub fn u64_at(buf: &[u8], off: usize) -> Option<u64> {
    field(buf, off).map(u64::from_le_bytes)
}

/// Store a 32-bit word at `off`; `None` if the buffer is too short.
pub fn put_u32(buf: &mut [u8], off: usize, value: u32) -> Option<()> {
    *field_mut(buf, off)? = value.to_le_bytes();
    Some(())
}

/// Store a 64-bit word at `off`; `None` if the buffer is too short.
pub fn put_u64(buf: &mut [u8], off: usize, value: u64) -> Option<()> {
    *field_mut(buf, off)? = value.to_le_bytes();
    Some(())
}

/// The bytes of a C string up to (not including) its first NUL, or all of
/// them if there is none.
pub fn until_nul(buf: &[u8]) -> &[u8] {
    match buf.iter().position(|&b| b == 0) {
        Some(n) => buf.get(..n).unwrap_or(buf),
        None => buf,
    }
}

/// A string argument: at least a terminator, and ending with one.
pub fn is_cstring(buf: &[u8]) -> bool {
    buf.last() == Some(&0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_and_out_of_bounds() {
        let mut b = [0u8; 12];
        assert_eq!(put_u32(&mut b, 8, 0xdead_beef), Some(()));
        assert_eq!(put_u32(&mut b, 9, 1), None);
        assert_eq!(put_u32(&mut b, usize::MAX, 1), None);
        assert_eq!(u32_at(&b, 8), Some(0xdead_beef));
        assert_eq!(u32_at(&b, 9), None);
        assert_eq!(put_u64(&mut b, 4, 0x0102_0304_0506_0708), Some(()));
        assert_eq!(u64_at(&b, 4), Some(0x0102_0304_0506_0708));
        assert_eq!(u64_at(&b, 5), None);
        assert_eq!(u64_at(&b, usize::MAX - 2), None);
    }

    #[test]
    fn strings() {
        assert!(is_cstring(b"a\0"));
        assert!(is_cstring(b"\0"));
        assert!(!is_cstring(b""));
        assert!(!is_cstring(b"abc"));
        assert_eq!(until_nul(b"ab\0cd\0"), b"ab");
        assert_eq!(until_nul(b"abc"), b"abc");
    }
}
