//! Uncompressed, big-endian Java Edition NBT. The named file root and
//! anonymous network root are distinct entry points; compression belongs
//! to the transport. Strings use canonical Java modified UTF-8, not ordinary
//! UTF-8; invalid encodings and unpaired UTF-16 surrogates are rejected.
//! Compound field order is canonicalized, and negative collection sizes are
//! rejected rather than adopting a version-specific permissive interpretation.

mod codec;
mod encoding;
mod text;
pub use crate::ydata;

pub use codec::{NbtError, NbtErrorKind, read_named, read_network, write_named, write_network};
pub use encoding::{NbtCompoundEncoding, NbtCompoundError};
// Source compatibility for consumers of the external NBT adapter. These
// are aliases of the canonical SDK kinds, never a second data model.
pub use crate::{
    DataCompound as NbtCompound, DataKind as NbtTag, DataLimits as NbtReadLimits,
    DataList as NbtList, DataValue as NbtValue,
};
