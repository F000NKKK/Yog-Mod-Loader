//! Strict tagged record replies use the actual Schema generated for the
//! exported Rust type. The field names, optional fields and nested shapes are
//! not repeated in a second transport schema.
use yog_data::{Reader, Schema, Shape, Value, ValueRef, schema::StructShape};

use super::{ExportResultScalar, WireResult};

pub(super) struct RecordPayload<T>(pub(super) T);

impl<T: Schema> Schema for RecordPayload<T> {
    fn shape() -> Shape {
        T::shape()
    }

    fn read(value: &ValueRef<'_>, cx: &mut Reader<'_>) -> Option<Self> {
        T::read(value, cx).map(Self)
    }

    fn write(&self) -> Value {
        self.0.write()
    }
}

impl<T: Schema> ExportResultScalar for RecordPayload<T> {
    fn canonical(value: &ValueRef<'_>) -> bool {
        match T::shape() {
            Shape::Struct(record) => record_value(&record, value),
            Shape::Optional(item) => {
                let Shape::Struct(record) = item() else {
                    return false;
                };
                value.is_null() || record_value(&record, value)
            }
            _ => false,
        }
    }
}

/// Validate the tagged value without coercing numbers, copying strings or
/// constructing an owned dynamic Value tree. The subsequent Schema::read
/// retains the provider's exact numeric widths, defaults and range checks.
fn canonical_value(shape: &Shape, value: &ValueRef<'_>) -> bool {
    match (shape, value) {
        (Shape::Bool, ValueRef::Bool(_))
        | (Shape::Int { .. }, ValueRef::Int(_))
        | (Shape::Float { .. }, ValueRef::Float(_))
        | (Shape::Bytes, ValueRef::Bytes(_)) => true,
        (Shape::Str, _) => String::canonical(value),
        (Shape::List(item), ValueRef::List(values)) => {
            let item = item();
            values.iter().all(|value| canonical_value(&item, value))
        }
        (Shape::Optional(item), _) => {
            let item = item();
            // Nested optional and unit/Any collapse distinct cases on this
            // tagged wire and are not admitted by the checked descriptor.
            !matches!(item, Shape::Any | Shape::Optional(_))
                && (value.is_null() || canonical_value(&item, value))
        }
        (Shape::Struct(record), _) => record_value(record, value),
        // Dynamic/enum/named/ref shapes require their own checked contract.
        _ => false,
    }
}

fn record_value(record: &StructShape, value: &ValueRef<'_>) -> bool {
    let ValueRef::Map(entries) = value else {
        return false;
    };
    if entries.len() > record.fields.len()
        || entries
            .keys()
            .any(|key| !record.fields.iter().any(|field| field.name == key))
    {
        return false;
    }
    record.fields.iter().all(|field| {
        let mut values = entries
            .iter()
            .filter_map(|(key, value)| (key == field.name).then_some(value));
        match values.next() {
            None => !field.required,
            Some(value) => values.next().is_none() && canonical_value(&(field.shape)(), value),
        }
    })
}

/// Read a checked tagged Result whose success is a Schema record or an
/// optional record. Outer None is transport failure; Ok(None) remains a
/// successful missing record. Compound fields use the generated Schema's
/// actual wire keys and shapes, including nested records and lists.
///
/// This is a separate entry point so positional packed imports and existing
/// scalar Result callers retain their established ABI and behavior.
#[doc(hidden)]
pub fn call_export_record_result<A: Schema, T: Schema, E: ExportResultScalar>(
    mod_id: &str,
    name: &str,
    args: &A,
) -> Option<Result<T, E>> {
    super::super::interop::call_export::<A, WireResult<RecordPayload<T>, E>>(mod_id, name, args)
        .map(|wire| wire.0.map(|payload| payload.0))
}

#[cfg(test)]
mod tests;
