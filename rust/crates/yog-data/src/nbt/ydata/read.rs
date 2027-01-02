use super::{MAX_DEPTH, YDataError, list};
use crate::Value;
use crate::nbt::{NbtCompound, NbtList, NbtReadLimits, NbtTag, NbtValue};

/// A completed subtree and its maximum container depth.
struct Subtree {
    value: NbtValue,
    depth: usize,
}

pub(super) fn model(value: Value, limits: NbtReadLimits) -> Result<NbtValue, YDataError> {
    let nodes = list(value)?;
    if nodes.len() > limits.max_values {
        return Err(YDataError::ValueLimit);
    }
    let mut stack = Vec::new();
    for node in nodes.into_iter().rev() {
        let subtree = read(node, &mut stack)?;
        stack.push(subtree);
    }
    if stack.len() != 1 {
        return Err(YDataError::Invalid);
    }
    stack
        .pop()
        .map(|tree| tree.value)
        .ok_or(YDataError::Invalid)
}

fn integer<T: TryFrom<i64>>(value: Value) -> Result<T, YDataError> {
    match value {
        Value::Int(n) => T::try_from(n).map_err(|_| YDataError::Invalid),
        _ => Err(YDataError::Invalid),
    }
}

fn tag(value: Value) -> Result<NbtTag, YDataError> {
    NbtTag::from_id(integer(value)?).ok_or(YDataError::Invalid)
}

fn text(value: Value) -> Result<String, YDataError> {
    match value {
        Value::Str(mut value) => {
            if value.starts_with("@@") {
                value.remove(0);
            } else if value.starts_with('@') {
                return Err(YDataError::Invalid);
            }
            Ok(value)
        }
        _ => Err(YDataError::Invalid),
    }
}

fn pair(value: Value) -> Result<[Value; 2], YDataError> {
    list(value)?.try_into().map_err(|_| YDataError::Invalid)
}

fn array<T: TryFrom<i64>>(value: Value) -> Result<Vec<T>, YDataError> {
    list(value)?.into_iter().map(integer).collect()
}

fn pop(stack: &mut Vec<Subtree>, depth: &mut usize) -> Result<NbtValue, YDataError> {
    let tree = stack.pop().ok_or(YDataError::Invalid)?;
    *depth = (*depth).max(tree.depth + 1);
    if *depth > MAX_DEPTH {
        return Err(YDataError::DepthLimit);
    }
    Ok(tree.value)
}

fn compound(
    keys: Value,
    stack: &mut Vec<Subtree>,
    depth: &mut usize,
) -> Result<NbtValue, YDataError> {
    let keys = list(keys)?;
    if keys.len() > stack.len() {
        return Err(YDataError::Invalid);
    }
    let mut fields = NbtCompound::new();
    *depth = 1;
    for key in keys {
        let key = text(key)?;
        let value = pop(stack, depth)?;
        if fields.insert(key, value).is_some() {
            return Err(YDataError::Invalid);
        }
    }
    Ok(NbtValue::Compound(fields))
}

fn elements(
    payload: Value,
    stack: &mut Vec<Subtree>,
    depth: &mut usize,
) -> Result<NbtValue, YDataError> {
    let [kind, count] = pair(payload)?;
    let kind = tag(kind)?;
    let count: usize = integer(count)?;
    if count > stack.len() {
        return Err(YDataError::Invalid);
    }
    *depth = 1;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let child = pop(stack, depth)?;
        if child.tag() != kind {
            return Err(YDataError::Invalid);
        }
        values.push(child);
    }
    NbtList::new(kind, values)
        .map(NbtValue::List)
        .ok_or(YDataError::Invalid)
}

fn read(node: Value, stack: &mut Vec<Subtree>) -> Result<Subtree, YDataError> {
    let [kind, payload] = pair(node)?;
    let mut depth = 0;
    let value = match tag(kind)? {
        NbtTag::End => return Err(YDataError::Invalid),
        NbtTag::Byte => NbtValue::Byte(integer(payload)?),
        NbtTag::Short => NbtValue::Short(integer(payload)?),
        NbtTag::Int => NbtValue::Int(integer(payload)?),
        NbtTag::Long => NbtValue::Long(integer(payload)?),
        NbtTag::Float => {
            NbtValue::Float(f32::from_ne_bytes(integer::<i32>(payload)?.to_ne_bytes()))
        }
        NbtTag::Double => {
            NbtValue::Double(f64::from_ne_bytes(integer::<i64>(payload)?.to_ne_bytes()))
        }
        NbtTag::String => NbtValue::String(text(payload)?),
        NbtTag::ByteArray => match payload {
            Value::Bytes(bytes) => NbtValue::ByteArray(
                bytes
                    .into_iter()
                    .map(|byte| i8::from_ne_bytes([byte]))
                    .collect(),
            ),
            _ => return Err(YDataError::Invalid),
        },
        NbtTag::IntArray => NbtValue::IntArray(array(payload)?),
        NbtTag::LongArray => NbtValue::LongArray(array(payload)?),
        NbtTag::Compound => compound(payload, stack, &mut depth)?,
        NbtTag::List => elements(payload, stack, &mut depth)?,
    };
    Ok(Subtree { value, depth })
}
