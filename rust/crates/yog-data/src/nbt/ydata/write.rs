use super::{MAX_DEPTH, YDataError};
use crate::nbt::{NbtReadLimits, NbtValue};
use crate::{Value, typed};

pub(super) fn model(value: &NbtValue, limits: NbtReadLimits) -> Result<Value, YDataError> {
    let mut nodes = Vec::new();
    let mut stack = vec![(value, 1)];
    while let Some((value, depth)) = stack.pop() {
        if depth > MAX_DEPTH && matches!(value, NbtValue::Compound(_) | NbtValue::List(_)) {
            return Err(YDataError::DepthLimit);
        }
        let children = match value {
            NbtValue::Compound(fields) => fields.len(),
            NbtValue::List(list) => list.values().len(),
            _ => 0,
        };
        if nodes
            .len()
            .saturating_add(stack.len())
            .saturating_add(1)
            .saturating_add(children)
            > limits.max_values
        {
            return Err(YDataError::ValueLimit);
        }
        nodes.push(Value::List(vec![
            Value::Int(i64::from(value.tag() as u8)),
            payload(value)?,
        ]));
        match value {
            NbtValue::Compound(fields) => {
                stack.extend(fields.values().rev().map(|child| (child, depth + 1)))
            }
            NbtValue::List(list) => {
                stack.extend(list.values().iter().rev().map(|child| (child, depth + 1)))
            }
            _ => {}
        }
    }
    Ok(Value::List(nodes))
}

fn text(value: &str) -> Value {
    Value::Str(typed::escape_at(value))
}

fn integers<T: Copy + Into<i64>>(values: &[T]) -> Value {
    Value::List(
        values
            .iter()
            .map(|value| Value::Int((*value).into()))
            .collect(),
    )
}

fn payload(value: &NbtValue) -> Result<Value, YDataError> {
    Ok(match value {
        NbtValue::Byte(v) => Value::Int(i64::from(*v)),
        NbtValue::Short(v) => Value::Int(i64::from(*v)),
        NbtValue::Int(v) => Value::Int(i64::from(*v)),
        NbtValue::Long(v) => Value::Int(*v),
        NbtValue::Float(v) => Value::Int(i64::from(i32::from_ne_bytes(v.to_ne_bytes()))),
        NbtValue::Double(v) => Value::Int(i64::from_ne_bytes(v.to_ne_bytes())),
        NbtValue::String(v) => text(v),
        NbtValue::ByteArray(v) => Value::Bytes(v.iter().map(|v| v.to_ne_bytes()[0]).collect()),
        NbtValue::IntArray(v) => integers(v),
        NbtValue::LongArray(v) => integers(v),
        NbtValue::Compound(fields) => Value::List(fields.keys().map(|key| text(key)).collect()),
        NbtValue::List(list) => Value::List(vec![
            Value::Int(i64::from(list.element_tag() as u8)),
            Value::Int(i64::try_from(list.values().len()).map_err(|_| YDataError::ValueLimit)?),
        ]),
    })
}
