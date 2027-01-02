use std::{fmt, str::Utf8Error};

use super::{NbtCompound, NbtError, NbtReadLimits, NbtValue, read_network, write_network};
use crate::snbt::{self, SnbtError, SnbtErrorKind, SnbtWriteError};

/// Encoding of an anonymous Minecraft compound snapshot.
///
/// The transport or version adapter selects the encoding; domain code uses
/// the same owned [`NbtCompound`] regardless of how Minecraft stores it.
/// Named binary file roots and compression remain separate from this API.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NbtCompoundEncoding {
    Network,
    ClassicSnbt,
    ModernSnbt,
}

/// A compound transport conversion failed. The underlying codec's error
/// (including its original offset) is preserved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NbtCompoundError {
    Binary(NbtError),
    InvalidUtf8(Utf8Error),
    TextRead(SnbtError),
    TextWrite(SnbtWriteError),
}

impl fmt::Display for NbtCompoundError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary(error) => error.fmt(out),
            Self::InvalidUtf8(error) => error.fmt(out),
            Self::TextRead(error) => error.fmt(out),
            Self::TextWrite(error) => error.fmt(out),
        }
    }
}

impl std::error::Error for NbtCompoundError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Binary(error) => error,
            Self::InvalidUtf8(error) => error,
            Self::TextRead(error) => error,
            Self::TextWrite(error) => error,
        })
    }
}

impl NbtCompoundEncoding {
    /// Decode exactly one compound with the explicitly selected encoding.
    /// No format guessing or retry under another dialect is performed.
    pub fn read(
        self,
        bytes: &[u8],
        limits: NbtReadLimits,
    ) -> Result<NbtCompound, NbtCompoundError> {
        match self {
            Self::Network => read_network(bytes, limits).map_err(NbtCompoundError::Binary),
            Self::ClassicSnbt => read_text(bytes, limits, snbt::read_value),
            Self::ModernSnbt => read_text(bytes, limits, snbt::read_modern_value),
        }
    }

    /// Encode a borrowed compound without cloning its tree. Values that the
    /// chosen dialect cannot represent exactly return a codec error.
    pub fn write(self, fields: &NbtCompound) -> Result<Vec<u8>, NbtCompoundError> {
        match self {
            Self::Network => write_network(fields).map_err(NbtCompoundError::Binary),
            Self::ClassicSnbt | Self::ModernSnbt => {
                snbt::write_compound(fields, self == Self::ModernSnbt)
                    .map(String::into_bytes)
                    .map_err(NbtCompoundError::TextWrite)
            }
        }
    }
}

fn read_text(
    bytes: &[u8],
    limits: NbtReadLimits,
    parse: fn(&str, NbtReadLimits) -> Result<NbtValue, SnbtError>,
) -> Result<NbtCompound, NbtCompoundError> {
    if bytes.len() > limits.max_bytes {
        return Err(NbtCompoundError::TextRead(SnbtError {
            offset: 0,
            kind: SnbtErrorKind::ByteLimit,
        }));
    }
    let text = std::str::from_utf8(bytes).map_err(NbtCompoundError::InvalidUtf8)?;
    match parse(text, limits).map_err(NbtCompoundError::TextRead)? {
        NbtValue::Compound(fields) => Ok(fields),
        _ => Err(NbtCompoundError::TextRead(SnbtError {
            offset: text.len() - text.trim_start().len(),
            kind: SnbtErrorKind::ExpectedCompound,
        })),
    }
}
