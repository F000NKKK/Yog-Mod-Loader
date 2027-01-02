use super::{compound::quote, parser::MAX_DEPTH};
use crate::nbt::{NbtCompound, NbtList, NbtTag, NbtValue};
use std::fmt::{self, Write};

/// SNBT cannot faithfully express every binary NBT payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnbtWriteError {
    NonFiniteNumber,
    TypedEmptyList,
    DepthLimit,
    /// Modern SNBT reserves the empty key for mixed-list serialization.
    EmptyKey,
    /// A binary list of wrappers cannot be reconstructed by modern SNBT.
    NonCanonicalList,
}

impl fmt::Display for SnbtWriteError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Cannot write SNBT: {self:?}")
    }
}

impl std::error::Error for SnbtWriteError {}

/// Render a typed payload as classic SNBT. Refuse values which cannot be
/// round-tripped exactly, including non-finite floats and typed empty lists.
pub fn write_value(value: &NbtValue) -> Result<String, SnbtWriteError> {
    let mut output = String::new();
    emit(&mut output, value, 1, false)?;
    Ok(output)
}

/// Render the Minecraft 1.21.5 dialect from the same binary payload model.
/// Mixed lists are restored to their logical elements, not exposed as
/// implementation-specific empty-key wrapper compounds. Unrepresentable
/// binary payloads are refused rather than silently changing the wire form.
pub fn write_modern_value(value: &NbtValue) -> Result<String, SnbtWriteError> {
    let mut output = String::new();
    emit(&mut output, value, 1, true)?;
    Ok(output)
}

/// Write a borrowed root compound through the same writer as a root value.
pub(crate) fn write_compound(fields: &NbtCompound, modern: bool) -> Result<String, SnbtWriteError> {
    let mut output = String::new();
    emit_compound(&mut output, fields, 1, modern)?;
    Ok(output)
}

fn emit(
    output: &mut String,
    value: &NbtValue,
    depth: usize,
    modern: bool,
) -> Result<(), SnbtWriteError> {
    if depth > MAX_DEPTH {
        return Err(SnbtWriteError::DepthLimit);
    }
    if modern && depth == MAX_DEPTH {
        let nonempty_array = match value {
            NbtValue::ByteArray(values) => !values.is_empty(),
            NbtValue::IntArray(values) => !values.is_empty(),
            NbtValue::LongArray(values) => !values.is_empty(),
            _ => false,
        };
        if nonempty_array {
            return Err(SnbtWriteError::DepthLimit);
        }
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
        NbtValue::String(s) => quote_text(output, s, modern),
        NbtValue::ByteArray(values) => array(output, "B", values, "b"),
        NbtValue::IntArray(values) => array(output, "I", values, ""),
        NbtValue::LongArray(values) => array(output, "L", values, "L"),
        NbtValue::List(list) => emit_list(output, list, depth, modern)?,
        NbtValue::Compound(fields) => emit_compound(output, fields, depth, modern)?,
    }
    Ok(())
}

fn emit_list(
    output: &mut String,
    list: &NbtList,
    depth: usize,
    modern: bool,
) -> Result<(), SnbtWriteError> {
    if list.values().is_empty() && list.element_tag() != NbtTag::End {
        return Err(SnbtWriteError::TypedEmptyList);
    }
    if modern && list.element_tag() == NbtTag::Compound {
        let mut first = None;
        let mut mixed = false;
        let mut has_wrapper = false;
        for element in list.values() {
            let logical = logical_element(element)?;
            has_wrapper |= logical.is_some();
            let tag = logical.unwrap_or(element).tag();
            mixed |= *first.get_or_insert(tag) != tag;
        }
        // If every logical element has the same type the parser would emit
        // a homogeneous list, destroying the original compound-list type.
        if has_wrapper && !mixed {
            return Err(SnbtWriteError::NonCanonicalList);
        }
    }
    output.push('[');
    for (i, element) in list.values().iter().enumerate() {
        comma(output, i);
        if modern && let Some(logical) = logical_element(element)? {
            emit(output, logical, depth + 2, modern)?;
        } else {
            emit(output, element, depth + 1, modern)?;
        }
    }
    output.push(']');
    Ok(())
}

fn emit_compound(
    output: &mut String,
    fields: &NbtCompound,
    depth: usize,
    modern: bool,
) -> Result<(), SnbtWriteError> {
    output.push('{');
    for (i, (key, value)) in fields.iter().enumerate() {
        comma(output, i);
        if modern && key.is_empty() {
            return Err(SnbtWriteError::EmptyKey);
        }
        quote_text(output, key, modern);
        output.push(':');
        emit(output, value, depth + 1, modern)?;
    }
    output.push('}');
    Ok(())
}

// Only a single-field, non-compound wrapper can be constructed by a
// modern mixed-list parser. Other empty-key compounds are ambiguous.
fn logical_element(value: &NbtValue) -> Result<Option<&NbtValue>, SnbtWriteError> {
    if let NbtValue::Compound(fields) = value
        && let Some(wrapped) = fields.get("")
    {
        if fields.len() != 1 || wrapped.tag() == NbtTag::Compound {
            return Err(SnbtWriteError::EmptyKey);
        }
        return Ok(Some(wrapped));
    }
    Ok(None)
}

fn quote_text(output: &mut String, value: &str, modern: bool) {
    if !modern {
        quote(output, value);
        return;
    }
    output.push('"');
    for c in value.chars() {
        match c {
            '\\' | '"' => {
                output.push('\\');
                output.push(c);
            }
            c if c.is_control() => {
                let _ = write!(output, "\\u{:04x}", u32::from(c));
            }
            c => output.push(c),
        }
    }
    output.push('"');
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
