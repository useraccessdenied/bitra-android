// SPDX-License-Identifier: GPL-3.0-or-later
//! Splitting paths from the remote processor.

use core::ffi::CStr;

use crate::Errno;

/// The segments of a path (without its leading slashes): each segment and
/// whether a slash follows it (then it must be a directory). Repeated slashes
/// count as one, so no segment is empty.
pub(crate) struct Segments<'p> {
    rest: &'p [u8],
}

impl<'p> Segments<'p> {
    pub(crate) fn new(path: &'p [u8]) -> Self {
        Self { rest: path }
    }
}

fn trim_slashes(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|&&b| b == b'/').count();
    s.get(n..).unwrap_or(&[])
}

impl<'p> Iterator for Segments<'p> {
    type Item = (&'p [u8], bool);

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let (seg, after, dir) = match self.rest.iter().position(|&b| b == b'/') {
            Some(i) => (self.rest.get(..i)?, self.rest.get(i..)?, true),
            None => (self.rest, &[][..], false),
        };
        self.rest = trim_slashes(after);
        Some((seg, dir))
    }
}

/// Whether a path starts at the root, and the rest of it.
pub(crate) fn split_root(path: &[u8]) -> (bool, &[u8]) {
    if path.first() == Some(&b'/') { (true, trim_slashes(path)) } else { (false, path) }
}

/// Split a name to create, remove or rename into the directory part and the
/// last segment. The directory part is empty if the name has no slash (then
/// it is relative to the starting directory) and `/` if the only slash is the
/// first character. A trailing slash, an empty name and a last segment of `.`
/// or `..` are refused: they do not name a single new entry.
pub(crate) fn split_name(name: &[u8]) -> Result<(&[u8], &[u8]), Errno> {
    if name.is_empty() || name.last() == Some(&b'/') {
        return Err(Errno::EINVAL);
    }
    let (dir, base) = match name.iter().rposition(|&b| b == b'/') {
        None => (&[][..], name),
        Some(0) => (&b"/"[..], name.get(1..).ok_or(Errno::EINVAL)?),
        Some(i) => (name.get(..i).ok_or(Errno::EINVAL)?, name.get(i + 1..).ok_or(Errno::EINVAL)?),
    };
    if base == b"." || base == b".." {
        return Err(Errno::EINVAL);
    }
    Ok((dir, base))
}

/// A single path segment as a C string, in a buffer on the stack.
pub(crate) struct NameBuf([u8; 256]);

impl NameBuf {
    pub(crate) fn new() -> Self {
        Self([0; 256])
    }

    /// The segment with a terminator. Longer than `NAME_MAX` (255) is
    /// `ENAMETOOLONG`; a NUL inside, a slash, `.`, `..` or an empty segment
    /// is `EINVAL`.
    pub(crate) fn cstr(&mut self, seg: &[u8]) -> Result<&CStr, Errno> {
        if seg.is_empty() || seg == b"." || seg == b".." || seg.contains(&b'/') {
            return Err(Errno::EINVAL);
        }
        let len = seg.len();
        self.0.get_mut(..len).filter(|_| len < 256).ok_or(Errno::ENAMETOOLONG)?.copy_from_slice(seg);
        *self.0.get_mut(len).ok_or(Errno::ENAMETOOLONG)? = 0;
        CStr::from_bytes_with_nul(self.0.get(..=len).ok_or(Errno::ENAMETOOLONG)?).map_err(|_| Errno::EINVAL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn segs(p: &[u8]) -> Vec<(&[u8], bool)> {
        let (_, rest) = split_root(p);
        Segments::new(rest).collect()
    }

    #[test]
    fn segments() {
        assert_eq!(segs(b""), []);
        assert_eq!(segs(b"/"), []);
        assert_eq!(segs(b"///"), []);
        assert_eq!(segs(b"a"), [(&b"a"[..], false)]);
        assert_eq!(segs(b"/a/"), [(&b"a"[..], true)]);
        assert_eq!(segs(b"a//b/./..//c"), [(&b"a"[..], true), (b"b", true), (b".", true), (b"..", true), (b"c", false)]);
        assert_eq!(split_root(b"//x"), (true, &b"x"[..]));
        assert_eq!(split_root(b"x/"), (false, &b"x/"[..]));
    }

    #[test]
    fn names() {
        assert_eq!(split_name(b"a"), Ok((&b""[..], &b"a"[..])));
        assert_eq!(split_name(b"/a"), Ok((&b"/"[..], &b"a"[..])));
        assert_eq!(split_name(b"/x/y/a"), Ok((&b"/x/y"[..], &b"a"[..])));
        assert_eq!(split_name(b"x//a"), Ok((&b"x/"[..], &b"a"[..])));
        assert_eq!(split_name(b""), Err(Errno::EINVAL));
        assert_eq!(split_name(b"/"), Err(Errno::EINVAL));
        assert_eq!(split_name(b"a/"), Err(Errno::EINVAL));
        assert_eq!(split_name(b"a/."), Err(Errno::EINVAL));
        assert_eq!(split_name(b".."), Err(Errno::EINVAL));
    }

    #[test]
    fn name_buffer() {
        let mut b = NameBuf::new();
        assert_eq!(b.cstr(b"abc").unwrap().to_bytes(), b"abc");
        assert_eq!(b.cstr(&[b'x'; 255]).unwrap().to_bytes().len(), 255);
        assert_eq!(b.cstr(&[b'x'; 256]).unwrap_err(), Errno::ENAMETOOLONG);
        assert_eq!(b.cstr(b"a\0b").unwrap_err(), Errno::EINVAL);
        assert_eq!(b.cstr(b"").unwrap_err(), Errno::EINVAL);
        assert_eq!(b.cstr(b"..").unwrap_err(), Errno::EINVAL);
        assert_eq!(b.cstr(b"a/b").unwrap_err(), Errno::EINVAL);
    }
}
