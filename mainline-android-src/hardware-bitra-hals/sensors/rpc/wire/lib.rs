// SPDX-License-Identifier: GPL-3.0-or-later
//! The FastRPC reverse-tunnel wire format, without allocation.
//!
//! A remote processor (a Qualcomm Hexagon DSP) calls services on the
//! application processor through `adsp_listener_next2`. Each call arrives as
//! one byte stream that holds its input buffers; the answer goes back as one
//! byte stream that holds its output buffers. This crate decodes and encodes
//! those streams ([`inbuf`], [`outbuf`]), describes the methods
//! ([`def`], [`methods`]), checks a call against its method definition and
//! computes the sizes of its output buffers ([`plan`]), and marshals the few
//! calls the daemon itself makes to the remote processor ([`client`]).
//!
//! Everything that comes from the remote processor is untrusted: every
//! function here returns an error instead of panicking on bad input.

#![no_std]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic))]

#[cfg(test)]
extern crate std;

pub mod aee;
pub mod bytes;
pub mod client;
pub mod def;
pub mod inbuf;
pub mod methods;
pub mod outbuf;
pub mod plan;
pub mod scalars;

pub use inbuf::{InBufs, Span};
pub use outbuf::OutBufs;
pub use scalars::Scalars;
