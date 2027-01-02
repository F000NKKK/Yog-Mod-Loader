use super::{compound::quote, parser::MAX_DEPTH};
use crate::nbt::{NbtCompound, NbtList, NbtTag, NbtValue};
use std::fmt::{self, Write};

/// Classic SNBT cannot faithfully express every binary NBT payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnbtWriteError {
    NonFiniteNumber,
    TypedEmptyList,
    DepthLimit,
}

impl fmt::Display for SnbtWriteError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Cannot write classic SNBT: {self:?}")
    }
}

impl std::error::Error for SnbtWriteError {}

/// Render a typed payload as classic SNBT. Refuse values which cannot be
/// round-tripped exactly, including non-finite floats and typed empty lists.
pub fn write_value(value: &NbtValue) -> Result<String, SnbtWriteError> {
    let mut output = String::new();
    emit(&mut output, value, 1)?;
    Ok(output)
}

fn emit(output: &mut String, value: &NbtValue, depth: usize) -> Result<(), SnbtWriteError> {
    if depth > MAX_DEPTH {
        return Err(SnbtWriteError::DepthLimit);
    }
    match value {
        NbtValue::Byte(n) => {
            let _ = write!(output, "{n}b");
        }
        NbtValue::Short(n) => {
            let _ = write!(output, "{n}s");
        }
        NbtValue::Int(n) => {
            let _ = write!(output, "{n}");
        }
        NbtValue::Long(n) => {
            let _ = write!(output, "{n}L");
        }
        NbtValue::Float(n) if n.is_finite() => {
            let _ = write!(output, "{n:?}f");
        }
        NbtValue::Double(n) if n.is_finite() => {
            let _ = write!(output, "{n:?}d");
        }
        NbtValue::Float(_) | NbtValue::Double(_) => return Err(SnbtWriteError::NonFiniteNumber),
        NbtValue::String(s) => quote(output, s),
        NbtValue::ByteArray(values) => array(output, "B", values, "b"),
        NbtValue::IntArray(values) => array(output, "I", values, ""),
        NbtValue::LongArray(values) => array(output, "L", values, "L"),
        NbtValue::List(list) => emit_list(output, list, depth)?,
        NbtValue::Compound(fields) => emit_compound(output, fields, depth)?,
    }
    Ok(())
}

fn emit_list(output: &mut String, list: &NbtList, depth: usize) -> Result<(), SnbtWriteError> {
    if list.values().is_empty() && list.element_tag() != NbtTag::End {
        return Err(SnbtWriteError::TypedEmptyList);
    }
    output.push('[');
    for (i, element) in list.values().iter().enumerate() {
        comma(output, i);
        emit(output, element, depth + 1)?;
    }
    output.push(']');
    Ok(())
}

fn emit_compound(
    output: &mut String,
    fields: &NbtCompound,
    depth: usize,
) -> Result<(), SnbtWriteError> {
    output.push('{');
    for (i, (key, value)) in fields.iter().enumerate() {
        comma(output, i);
        quote(output, key);
        output.push(':');
        emit(output, value, depth + 1)?;
    }
    output.push('}');
    Ok(())
}

fn comma(output: &mut String, index: usize) {
    if index != 0 {
        output.push(',');
    }
}

fn array<T: fmt::Display>(output: &mut String, tag: &str, values: &[T], suffix: &str) {
    let _ = write!(output, "[{tag};");
    for (i, value) in values.iter().enumerate() {
        comma(output, i);
        let _ = write!(output, "{value}{suffix}");
    }
    output.push(']');
}
