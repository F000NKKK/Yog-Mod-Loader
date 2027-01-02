use super::{MAX_DEPTH, YDataError, list};
use crate::Value;
use crate::{DataCompound, DataKind, DataLimits, DataList, DataValue};

/// A completed subtree and its maximum container depth.
struct Subtree {
    value: DataValue,
    depth: usize,
}

pub(super) fn model(value: Value, limits: DataLimits) -> Result<DataValue, YDataError> {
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

fn tag(value: Value) -> Result<DataKind, YDataError> {
    DataKind::from_id(integer(value)?).ok_or(YDataError::Invalid)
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

fn pop(stack: &mut Vec<Subtree>, depth: &mut usize) -> Result<DataValue, YDataError> {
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
) -> Result<DataValue, YDataError> {
    let keys = list(keys)?;
    if keys.len() > stack.len() {
        return Err(YDataError::Invalid);
    }
    let mut fields = DataCompound::new();
    *depth = 1;
    for key in keys {
        let key = text(key)?;
        let value = pop(stack, depth)?;
        if fields.insert(key, value).is_some() {
            return Err(YDataError::Invalid);
        }
    }
    Ok(DataValue::Compound(fields))
}

fn elements(
    payload: Value,
    stack: &mut Vec<Subtree>,
    depth: &mut usize,
) -> Result<DataValue, YDataError> {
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
        if child.kind() != kind {
            return Err(YDataError::Invalid);
        }
        values.push(child);
    }
    DataList::new(kind, values)
        .map(DataValue::List)
        .ok_or(YDataError::Invalid)
}

fn read(node: Value, stack: &mut Vec<Subtree>) -> Result<Subtree, YDataError> {
    let [kind, payload] = pair(node)?;
    let mut depth = 0;
    let value = match tag(kind)? {
        DataKind::End => return Err(YDataError::Invalid),
        DataKind::Byte => DataValue::Byte(integer(payload)?),
        DataKind::Short => DataValue::Short(integer(payload)?),
        DataKind::Int => DataValue::Int(integer(payload)?),
        DataKind::Long => DataValue::Long(integer(payload)?),
        DataKind::Float => {
            DataValue::Float(f32::from_ne_bytes(integer::<i32>(payload)?.to_ne_bytes()))
        }
        DataKind::Double => {
            DataValue::Double(f64::from_ne_bytes(integer::<i64>(payload)?.to_ne_bytes()))
        }
        DataKind::String => DataValue::String(text(payload)?),
        DataKind::ByteArray => match payload {
            Value::Bytes(bytes) => DataValue::ByteArray(
                bytes
                    .into_iter()
                    .map(|byte| i8::from_ne_bytes([byte]))
                    .collect(),
            ),
            _ => return Err(YDataError::Invalid),
        },
        DataKind::IntArray => DataValue::IntArray(array(payload)?),
        DataKind::LongArray => DataValue::LongArray(array(payload)?),
        DataKind::Compound => compound(payload, stack, &mut depth)?,
        DataKind::List => elements(payload, stack, &mut depth)?,
    };
    Ok(Subtree { value, depth })
}
