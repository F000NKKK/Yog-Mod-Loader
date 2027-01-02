//! Typed Minecraft values carried by the existing Yog Data format.
//! A flat preorder list of nodes preserves Minecraft's 512 levels without
//! exceeding the underlying YData document's nesting limit.

mod read;
mod schema;
mod write;

use crate::Value;
use crate::{DataLimits, DataValue};
use std::fmt;

/// A typed value document could not be represented or decoded exactly.
#[derive(Debug)]
pub enum YDataError {
    Binary(crate::binary::DecodeError),
    Invalid,
    ByteLimit,
    ValueLimit,
    DepthLimit,
}

impl fmt::Display for YDataError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary(error) => error.fmt(out),
            other => write!(out, "typed Yog Data: {other:?}"),
        }
    }
}

impl std::error::Error for YDataError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Binary(error) => Some(error),
            _ => None,
        }
    }
}

const MAX_DEPTH: usize = 512;

/// Encode a typed value as a Yog Data document, with no embedded NBT bytes.
pub fn encode(value: &DataValue, limits: DataLimits) -> Result<Vec<u8>, YDataError> {
    let model = write::model(value, limits)?;
    let bytes = crate::binary::encode(&model);
    if bytes.len() > limits.max_bytes {
        return Err(YDataError::ByteLimit);
    }
    Ok(bytes)
}

/// Decode one typed Yog Data document, rejecting missing or surplus nodes.
pub fn decode(bytes: &[u8], limits: DataLimits) -> Result<DataValue, YDataError> {
    if bytes.len() > limits.max_bytes {
        return Err(YDataError::ByteLimit);
    }
    let model = crate::binary::decode(bytes).map_err(YDataError::Binary)?;
    read::model(model, limits)
}

fn list(value: Value) -> Result<Vec<Value>, YDataError> {
    match value {
        Value::List(items) => Ok(items),
        _ => Err(YDataError::Invalid),
    }
}
