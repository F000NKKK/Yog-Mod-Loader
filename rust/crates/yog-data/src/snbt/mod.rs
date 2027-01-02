//! Lossless access to the named fields of a Minecraft SNBT compound.
//!
//! Values retain their original spelling, including numeric suffixes, arrays,
//! nested compounds and whitespace. This is a structural text view, not a
//! binary NBT codec or a validator of version-specific tag value types.

mod compound;
mod parser;

pub use compound::SnbtCompound;
pub use parser::{SnbtError, SnbtErrorKind};
