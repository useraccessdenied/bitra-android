// SPDX-License-Identifier: GPL-3.0-or-later
//! Method definitions: how the arguments of a remote method are laid out.
//!
//! This mirrors the "interp4" definitions of libhexagonrpc. Scalar inputs and
//! the element counts of all sequences go, in argument order, into the
//! primary input buffer (input buffer 0). Scalar outputs go into the primary
//! output buffer (output buffer 0, present only when the method has scalar
//! outputs). Each sequence is a buffer of its own, after the primary one.
//!
//! Unlike the C version, the argument kinds that are only valid inside an
//! inner type ([`InnerArg`]) are a separate type, so a definition cannot put
//! a top-level-only kind into an inner type.

/// A top-level argument of a method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arg {
    /// A 32-bit input word in the primary input.
    Word32,
    /// A 64-bit input word in the primary input.
    Word64,
    /// Fixed-size input data of this many bytes in the primary input.
    Blob(u32),
    /// An input of an inner type (index into [`MethodDef::inner_types`]).
    Type(usize),
    /// An input sequence with elements of this many bytes: the element count
    /// in the primary input, the data in an input buffer of its own.
    BlobSeq(u32),
    /// An input sequence of inner-type instances (index into the inner types).
    TypeSeq(usize),
    /// Fixed-size output data of this many bytes in the primary output.
    OutBlob(u32),
    /// An output of an inner type.
    OutType(usize),
    /// An output sequence with elements of this many bytes: the element count
    /// in the primary input, the data in an output buffer of its own.
    OutBlobSeq(u32),
    /// An output sequence of inner-type instances.
    OutTypeSeq(usize),
}

/// A field of an inner (structure) type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InnerArg {
    /// Fixed-size data of this many bytes.
    Blob(u32),
    /// A sequence of elements of this many bytes: a 32-bit count in the
    /// structure, the data in a buffer of its own.
    BlobSeq(u32),
}

/// A method of a remote interface.
#[derive(Debug)]
pub struct MethodDef {
    /// The method number.
    pub msg_id: u32,
    pub args: &'static [Arg],
    pub inner_types: &'static [&'static [InnerArg]],
}

impl MethodDef {
    /// A method without arguments.
    pub const fn plain(msg_id: u32) -> Self {
        Self { msg_id, args: &[], inner_types: &[] }
    }

    /// A method with arguments but no inner types.
    pub const fn flat(msg_id: u32, args: &'static [Arg]) -> Self {
        Self { msg_id, args, inner_types: &[] }
    }

    /// Whether the method number travels as the first word of the primary
    /// input (method numbers above 30).
    pub const fn is_extended(&self) -> bool {
        self.msg_id > crate::scalars::MAX_DIRECT_METHOD
    }

    /// Whether the method has a primary output buffer.
    pub fn has_primary_output(&self) -> bool {
        self.args.iter().any(|a| matches!(a, Arg::OutBlob(_) | Arg::OutType(_)))
    }

    pub(crate) fn inner(&self, index: usize) -> Option<&'static [InnerArg]> {
        self.inner_types.get(index).copied()
    }
}
