// SPDX-License-Identifier: GPL-3.0-or-later
//! Printing names from the remote processor without allocating.

use std::fmt;

/// Displays bytes as text; bytes that are not UTF-8 are escaped as `\xNN`.
#[derive(Clone, Copy, Debug)]
pub struct Show<'a>(pub &'a [u8]);

impl fmt::Display for Show<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for chunk in self.0.utf8_chunks() {
            for c in chunk.valid().chars() {
                if c.is_control() {
                    write!(f, "{}", c.escape_default())?;
                } else {
                    write!(f, "{c}")?;
                }
            }
            for b in chunk.invalid() {
                write!(f, "\\x{b:02x}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes() {
        assert_eq!(Show(b"abc").to_string(), "abc");
        assert_eq!(Show(b"a\xffb\n").to_string(), "a\\xffb\\n");
    }
}
