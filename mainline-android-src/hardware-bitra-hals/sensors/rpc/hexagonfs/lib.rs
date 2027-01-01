// SPDX-License-Identifier: GPL-3.0-or-later
//! HexagonFS: the file tree hexagonrpcd serves to the remote processor.
//!
//! The remote processor sees a small virtual directory tree (`/vendor`,
//! `/mnt/vendor/persist`, `/usr/lib/qcom/adsp`, ...) whose leaves map to real
//! directories and files below the daemon's `-R` directory ([`tree`]).
//! Paths are resolved here, one segment at a time, so that `..` can never
//! leave the served tree, and open files and directories get small file
//! numbers from a fixed table ([`fs`]).
//!
//! The crate does no I/O itself: the operating system is a parameter
//! ([`os::Os`]), so the logic is `no_std` and can be tested without a disk.

#![no_std]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic))]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod errno;
pub mod fs;
pub mod os;
mod path;
pub mod tree;

pub use errno::Errno;
pub use fs::Fs;
pub use os::{Access, OpenMode, Os, PhysStat, Stat, Timespec, Whence};
pub use tree::{EntryId, Tree};

#[cfg(test)]
mod mem_os;
#[cfg(test)]
mod tests;
