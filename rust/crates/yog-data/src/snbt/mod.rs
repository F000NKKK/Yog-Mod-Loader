//! Classic Java Edition SNBT: a lossless structural view for exact edits
//! and a typed codec sharing the binary NBT payload model.
//!
//! Values retain their original spelling, including numeric suffixes, arrays,
//! nested compounds and whitespace in `SnbtCompound`. `read_value` and
//! `write_value` instead interpret payload types. Version-specific modern
//! SNBT syntax is outside this classic codec.

mod compound;
mod parser;
mod writer;

pub use compound::SnbtCompound;
pub use parser::{SnbtError, SnbtErrorKind, read_value};
pub use writer::{SnbtWriteError, write_value};
