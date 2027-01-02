//! Strict tagged compound replies use the actual Schema generated for the
//! exported Rust type. The field names, optional fields and nested shapes are
//! not repeated in a second transport schema.
use yog_data::{Reader, Schema, Shape, Value, ValueRef, schema::StructShape};

use super::{ExportResultScalar, WireResult};

pub(super) struct CompoundPayload<T, const LIST: bool>(pub(super) T);

pub(super) type RecordPayload<T> = CompoundPayload<T, false>;
pub(super) type ListPayload<T> = CompoundPayload<T, true>;

impl<T: Schema, const LIST: bool> Schema for CompoundPayload<T, LIST> {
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

impl<T: Schema, const LIST: bool> ExportResultScalar for CompoundPayload<T, LIST> {
    fn canonical(value: &ValueRef<'_>) -> bool {
        let allowed = |shape: &Shape| {
            if LIST {
                matches!(shape, Shape::List(_))
            } else {
                matches!(shape, Shape::Struct(_))
            }
        };
        let shape = T::shape();
        match &shape {
            Shape::Optional(item) => {
                let item = item();
                allowed(&item) && (value.is_null() || canonical_value(&item, value))
            }
            shape => allowed(shape) && canonical_value(shape, value),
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
        (Shape::Map(item), ValueRef::Map(entries)) => {
            let item = item();
            entries
                .iter()
                .all(|(_, value)| canonical_value(&item, value))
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
    record_fields(record, value, |_, field, value| {
        canonical_value(&(field.shape)(), value)
    })
}

type CanonicalField = fn(&ValueRef<'_>) -> bool;

/// Generated carriers provide a validator for each field in Schema order.
/// This retains heterogeneous tuple layouts that Shape::List(Any) erases.
#[doc(hidden)]
pub fn canonical_export_record<T: Schema>(
    value: &ValueRef<'_>,
    validators: &[CanonicalField],
) -> bool {
    let Shape::Struct(record) = T::shape() else {
        return false;
    };
    validators.len() == record.fields.len()
        && record_fields(&record, value, |index, _, value| validators[index](value))
}

/// Validate a tagged enum's exact case and fields, using the same ordered
/// validators as records. No dynamic payload is allocated or coerced.
#[doc(hidden)]
pub fn canonical_export_enum<T: Schema>(
    value: &ValueRef<'_>,
    validators: &[&[CanonicalField]],
) -> bool {
    let (Shape::Enum(shape), ValueRef::Map(entries)) = (T::shape(), value) else {
        return false;
    };
    let Some(tag) = shape.tag else {
        return false;
    };
    let mut tags = entries
        .iter()
        .filter_map(|(key, value)| (key == tag).then_some(value));
    let Some(ValueRef::Str(case)) = tags.next() else {
        return false;
    };
    if tags.next().is_some() || validators.len() != shape.variants.len() {
        return false;
    }
    let Some((index, variant)) = shape
        .variants
        .iter()
        .enumerate()
        .find(|(_, variant)| variant.name == *case)
    else {
        return false;
    };
    let fields = &variant.fields;
    let validators = validators[index];
    if fields.len() != validators.len()
        || fields.iter().any(|field| field.name == tag)
        || entries.len() > fields.len() + 1
        || entries
            .keys()
            .any(|key| key != tag && !fields.iter().any(|field| field.name == key))
    {
        return false;
    }
    checked_fields(fields, *entries, |index, _, value| validators[index](value))
}

fn record_fields(
    record: &StructShape,
    value: &ValueRef<'_>,
    canonical: impl Fn(usize, &yog_data::schema::Field, &ValueRef<'_>) -> bool,
) -> bool {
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
    checked_fields(&record.fields, *entries, canonical)
}

fn checked_fields(
    fields: &[yog_data::schema::Field],
    entries: yog_data::MapRef<'_>,
    canonical: impl Fn(usize, &yog_data::schema::Field, &ValueRef<'_>) -> bool,
) -> bool {
    fields.iter().enumerate().all(|(index, field)| {
        let mut values = entries
            .iter()
            .filter_map(|(key, value)| (key == field.name).then_some(value));
        match values.next() {
            None => !field.required,
            Some(value) => values.next().is_none() && canonical(index, field, value),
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

/// Read a verified tagged Result with a list or optional list success. The
/// generated list element Schema is validated recursively before decoding.
/// A null list, empty list, provider error and transport failure are distinct.
/// Packed byte arrays and dynamic/tuple descriptors are not list contracts.
#[doc(hidden)]
pub fn call_export_list_result<A: Schema, T: Schema, E: ExportResultScalar>(
    mod_id: &str,
    name: &str,
    args: &A,
) -> Option<Result<T, E>> {
    super::super::interop::call_export::<A, WireResult<ListPayload<T>, E>>(mod_id, name, args)
        .map(|wire| wire.0.map(|payload| payload.0))
}

#[cfg(test)]
mod tests;
