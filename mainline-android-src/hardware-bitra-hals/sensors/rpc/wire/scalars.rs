// SPDX-License-Identifier: GPL-3.0-or-later
//! The "scalars" word of a call: method number and buffer counts
//! (`REMOTE_SCALARS_*` of the Qualcomm SDK, `fastrpc.git/inc/remote.h`).

/// Methods with a number above 30 are called as method 31; their real number
/// is the first word of the primary input buffer.
pub const EXTENDED_METHOD: u32 = 31;

/// The highest method number that fits in the scalars word itself.
pub const MAX_DIRECT_METHOD: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scalars(pub u32);

impl Scalars {
    pub const fn make_x(attr: u32, method: u32, inbufs: u32, outbufs: u32, in_handles: u32, out_handles: u32) -> Self {
        Self(
            ((attr & 0x7) << 29)
                | ((method & 0x1f) << 24)
                | ((inbufs & 0xff) << 16)
                | ((outbufs & 0xff) << 8)
                | ((in_handles & 0x0f) << 4)
                | (out_handles & 0x0f),
        )
    }

    pub const fn make(method: u32, inbufs: u32, outbufs: u32) -> Self {
        Self::make_x(0, method, inbufs, outbufs, 0, 0)
    }

    pub const fn method(self) -> u32 {
        (self.0 >> 24) & 0x1f
    }

    pub const fn inbufs(self) -> usize {
        ((self.0 >> 16) & 0xff) as usize
    }

    pub const fn outbufs(self) -> usize {
        ((self.0 >> 8) & 0xff) as usize
    }

    pub const fn in_handles(self) -> u32 {
        (self.0 >> 4) & 0x0f
    }

    pub const fn out_handles(self) -> u32 {
        self.0 & 0x0f
    }

    /// Whether the call passes object handles (which are not supported).
    pub const fn has_handles(self) -> bool {
        self.0 & 0xff != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_round_trip() {
        let sc = Scalars::make_x(5, 31, 255, 7, 3, 9);
        assert_eq!(sc.method(), 31);
        assert_eq!(sc.inbufs(), 255);
        assert_eq!(sc.outbufs(), 7);
        assert_eq!(sc.in_handles(), 3);
        assert_eq!(sc.out_handles(), 9);
        assert!(sc.has_handles());
        assert_eq!(Scalars::make(4, 2, 2).0, 0x0402_0200);
        assert!(!Scalars::make(4, 2, 2).has_handles());
    }
}
