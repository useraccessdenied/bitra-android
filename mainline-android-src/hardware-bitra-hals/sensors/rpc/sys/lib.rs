// SPDX-License-Identifier: GPL-3.0-or-later
//! The Linux system calls hexagonrpcd needs that the Rust standard library
//! does not offer: the FastRPC ioctls, `*at()` file calls, directory streams,
//! memory mappings of DMA buffers and `kill()`.
//!
//! This is the only crate of the workspace with `unsafe` code. Each wrapper
//! is safe to call: it checks what the kernel will read or write through the
//! pointers it passes.
//!
//! The functions are those of the C library (glibc or musl); the structure
//! layouts and constants are those of 64-bit Linux on x86_64 and arm64.

#[cfg(not(all(any(target_os = "android", target_os = "linux"), target_pointer_width = "64", any(target_arch = "x86_64", target_arch = "aarch64"))))]
compile_error!("hexagonrpc-sys supports 64-bit Linux on x86_64 and aarch64 only");

pub mod fastrpc;
pub mod fs;
pub mod mem;
pub mod process;

mod ffi;
