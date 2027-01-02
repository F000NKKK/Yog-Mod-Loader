//! Java Edition SNBT: a lossless classic structural view for exact edits
//! and a typed codec sharing the binary NBT payload model.
//!
//! Values retain their original spelling, including numeric suffixes, arrays,
//! nested compounds and whitespace in `SnbtCompound`. `read_value` and
//! `write_value` instead interpret classic payload types. `read_modern_value`
//! explicitly opts into modern syntax and normalizes mixed lists to their
//! binary NBT representation. `write_modern_value` restores their logical
//! elements when the binary representation can be reproduced losslessly.

mod compound;
mod parser;
mod writer;

pub use compound::SnbtCompound;
pub use parser::{SnbtError, SnbtErrorKind, read_modern_value, read_value};
pub use writer::{SnbtWriteError, write_modern_value, write_value};

pub(crate) use writer::write_compound;
