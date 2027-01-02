//! Strict typed Result replies from native exports. The wire is the existing
//! Substrate Data tagged map, not a second result protocol.
mod record;
pub use record::{
    call_export_list_result, call_export_record_result, canonical_export_enum,
    canonical_export_record,
};

use std::{
    collections::{BTreeMap, HashMap},
    hash::BuildHasher,
};

use yog_data::{
    Reader, Schema, Shape, Value, ValueRef,
    schema::{RESULT_ERR, RESULT_OK},
};

/// Canonical typed payloads of a native export Result.
#[doc(hidden)]
pub trait ExportResultValue: Schema {
    fn canonical(value: &ValueRef<'_>) -> bool;
}

macro_rules! canonical {
    ($variant:ident; $($ty:ty),+ $(,)?) => {$(
        impl ExportResultValue for $ty {
            fn canonical(value: &ValueRef<'_>) -> bool {
                matches!(value, ValueRef::$variant(_))
            }
        }
    )+};
}

canonical!(Int; i8, i16, i32, i64, u8, u16, u32, u64);
canonical!(Float; f32, f64);
canonical!(Bool; bool);

impl ExportResultValue for () {
    fn canonical(value: &ValueRef<'_>) -> bool {
        matches!(value, ValueRef::Null)
    }
}

impl ExportResultValue for String {
    fn canonical(value: &ValueRef<'_>) -> bool {
        let ValueRef::Str(text) = value else {
            return false;
        };
        let mark = yog_data::names::TYPED;
        text.strip_prefix(mark)
            .is_none_or(|rest| rest.starts_with(mark))
    }
}

// Keep the original name for existing generated callers.
#[doc(hidden)]
pub use ExportResultValue as ExportResultScalar;

impl<T: ExportResultValue> ExportResultValue for Option<T> {
    fn canonical(value: &ValueRef<'_>) -> bool {
        !matches!(T::shape(), Shape::Any | Shape::Optional(_))
            && (value.is_null() || T::canonical(value))
    }
}

impl<T: ExportResultValue> ExportResultValue for Vec<T> {
    fn canonical(value: &ValueRef<'_>) -> bool {
        match (Self::shape(), value) {
            (Shape::Bytes, ValueRef::Bytes(_)) => true,
            (Shape::List(_), ValueRef::List(values)) => values.iter().all(T::canonical),
            _ => false,
        }
    }
}

fn canonical_map<T: ExportResultValue>(value: &ValueRef<'_>) -> bool {
    matches!(value, ValueRef::Map(entries) if entries.0.iter().all(|(_, item)| T::canonical(item)))
}

impl<T: ExportResultValue> ExportResultValue for BTreeMap<String, T> {
    fn canonical(value: &ValueRef<'_>) -> bool {
        canonical_map::<T>(value)
    }
}

impl<T: ExportResultValue, S: BuildHasher + Default> ExportResultValue for HashMap<String, T, S> {
    fn canonical(value: &ValueRef<'_>) -> bool {
        canonical_map::<T>(value)
    }
}

macro_rules! canonical_tuple {
    ($($ty:ident),+) => {
        impl<$($ty: ExportResultValue),+> ExportResultValue for ($($ty,)+) {
            #[allow(non_snake_case)]
            fn canonical(value: &ValueRef<'_>) -> bool {
                let ValueRef::List(values) = value else { return false };
                let [$($ty),+] = *values else { return false };
                $($ty::canonical($ty))&&+
            }
        }
    };
}

canonical_tuple!(A, B);
canonical_tuple!(A, B, C);
canonical_tuple!(A, B, C, D);

struct WireResult<T, E>(Result<T, E>);

impl<T: ExportResultValue, E: ExportResultValue> Schema for WireResult<T, E> {
    fn shape() -> Shape {
        Shape::Any
    }

    fn read(value: &ValueRef<'_>, cx: &mut Reader<'_>) -> Option<Self> {
        if let ValueRef::Map(map) = value
            && let [(key, payload)] = map.0
        {
            match *key {
                RESULT_OK if T::canonical(payload) => {
                    return T::read(payload, cx).map(|value| Self(Ok(value)));
                }
                RESULT_ERR if E::canonical(payload) => {
                    return E::read(payload, cx).map(|error| Self(Err(error)));
                }
                _ => {}
            }
        }
        cx.problem("expected one canonical Result case");
        None
    }

    fn write(&self) -> Value {
        self.0.write()
    }
}

/// A checked Result reply; outer None is transport failure, not Ok(None) or Err.
/// Read directly from the borrowed tagged payload, without an owned Value tree.
#[doc(hidden)]
pub fn call_export_result<A: Schema, T: ExportResultValue, E: ExportResultValue>(
    mod_id: &str,
    name: &str,
    args: &A,
) -> Option<Result<T, E>> {
    super::interop::call_export::<A, WireResult<T, E>>(mod_id, name, args).map(|wire| wire.0)
}

#[cfg(test)]
mod tests;
