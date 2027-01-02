use std::fmt;

use super::NbtReadLimits;

mod read;
mod write;

pub use read::{read_named, read_network};
pub use write::{write_named, write_network};

// The nesting limit enforced by Java Edition's NBT readers.
const MAX_DEPTH: usize = 512;

/// Why an NBT document could not be decoded or encoded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NbtErrorKind {
    UnexpectedEnd,
    InvalidTag,
    ExpectedCompound,
    InvalidLength,
    InvalidList,
    InvalidString,
    TrailingInput,
    DepthLimit,
    ByteLimit,
    ValueLimit,
}

/// NBT error with the byte offset at which the operation failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NbtError {
    pub offset: usize,
    pub kind: NbtErrorKind,
}

impl fmt::Display for NbtError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "NBT {:?} at byte {}", self.kind, self.offset)
    }
}

impl std::error::Error for NbtError {}
