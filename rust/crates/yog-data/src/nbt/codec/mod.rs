use std::fmt;

mod read;
mod write;

pub use read::{read_named, read_network};
pub use write::{write_named, write_network};

// The nesting limit enforced by Java Edition's NBT readers.
const MAX_DEPTH: usize = 512;

/// Resource budgets for reading untrusted NBT. Callers handling larger
/// trusted documents can supply larger limits; container depth remains bounded.
#[derive(Clone, Copy, Debug)]
pub struct NbtReadLimits {
    pub max_bytes: usize,
    pub max_values: usize,
}

impl Default for NbtReadLimits {
    fn default() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024,
            max_values: 1_000_000,
        }
    }
}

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
