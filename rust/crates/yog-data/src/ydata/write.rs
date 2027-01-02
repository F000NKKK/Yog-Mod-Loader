use super::{MAX_DEPTH, YDataError};
use crate::{DataLimits, DataValue};
use crate::{Value, typed};

pub(super) fn model(value: &DataValue, limits: DataLimits) -> Result<Value, YDataError> {
    collect(value, |value, depth, pending| {
        if depth > MAX_DEPTH && matches!(value, DataValue::Compound(_) | DataValue::List(_)) {
            return Err(YDataError::DepthLimit);
        }
        if pending > limits.max_values {
            return Err(YDataError::ValueLimit);
        }
        Ok(())
    })
}

/// Schema writers are infallible. Encode the exact value without truncating it;
/// the receiving schema restricts depth and value count.
pub(super) fn wire_model(value: &DataValue) -> Value {
    match collect(value, |_, _, _| Ok::<(), std::convert::Infallible>(())) {
        Ok(value) => value,
        Err(never) => match never {},
    }
}

fn collect<E>(
    value: &DataValue,
    mut check: impl FnMut(&DataValue, usize, usize) -> Result<(), E>,
) -> Result<Value, E> {
    let mut nodes = Vec::new();
    let mut stack = vec![(value, 1)];
    while let Some((value, depth)) = stack.pop() {
        let children = match value {
            DataValue::Compound(fields) => fields.len(),
            DataValue::List(list) => list.values().len(),
            _ => 0,
        };
        check(
            value,
            depth,
            nodes
                .len()
                .saturating_add(stack.len())
                .saturating_add(1)
                .saturating_add(children),
        )?;
        nodes.push(Value::List(vec![
            Value::Int(i64::from(value.kind() as u8)),
            payload(value),
        ]));
        match value {
            DataValue::Compound(fields) => {
                stack.extend(fields.values().rev().map(|child| (child, depth + 1)))
            }
            DataValue::List(list) => {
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

fn payload(value: &DataValue) -> Value {
    match value {
        DataValue::Byte(v) => Value::Int(i64::from(*v)),
        DataValue::Short(v) => Value::Int(i64::from(*v)),
        DataValue::Int(v) => Value::Int(i64::from(*v)),
        DataValue::Long(v) => Value::Int(*v),
        DataValue::Float(v) => Value::Int(i64::from(i32::from_ne_bytes(v.to_ne_bytes()))),
        DataValue::Double(v) => Value::Int(i64::from_ne_bytes(v.to_ne_bytes())),
        DataValue::String(v) => text(v),
        DataValue::ByteArray(v) => Value::Bytes(v.iter().map(|v| v.to_ne_bytes()[0]).collect()),
        DataValue::IntArray(v) => integers(v),
        DataValue::LongArray(v) => integers(v),
        DataValue::Compound(fields) => Value::List(fields.keys().map(|key| text(key)).collect()),
        DataValue::List(list) => Value::List(vec![
            Value::Int(i64::from(list.element_tag() as u8)),
            // A non-zero sized Vec cannot exceed isize::MAX bytes.
            Value::Int(list.values().len() as i64),
        ]),
    }
}
