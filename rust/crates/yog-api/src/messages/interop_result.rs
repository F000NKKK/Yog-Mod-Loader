//! Strict scalar and nullable scalar Result replies from native exports. The wire is the existing
//! Substrate Data tagged map, not a second result protocol.
mod record;
pub use record::{call_export_list_result, call_export_record_result};

use yog_data::{
    Reader, Schema, Shape, Value, ValueRef,
    schema::{RESULT_ERR, RESULT_OK},
};

/// Canonical scalar or nullable scalar payloads of a native export Result.
#[doc(hidden)]
pub trait ExportResultScalar: Schema {
    fn canonical(value: &ValueRef<'_>) -> bool;
}

macro_rules! canonical {
    ($variant:ident; $($ty:ty),+ $(,)?) => {$(
        impl ExportResultScalar for $ty {
            fn canonical(value: &ValueRef<'_>) -> bool {
                matches!(value, ValueRef::$variant(_))
            }
        }
    )+};
}

canonical!(Int; i8, i16, i32, i64, u8, u16, u32, u64);
canonical!(Float; f32, f64);
canonical!(Bool; bool);

impl ExportResultScalar for () {
    fn canonical(value: &ValueRef<'_>) -> bool {
        matches!(value, ValueRef::Null)
    }
}

impl ExportResultScalar for String {
    fn canonical(value: &ValueRef<'_>) -> bool {
        let ValueRef::Str(text) = value else {
            return false;
        };
        let mark = yog_data::names::TYPED;
        text.strip_prefix(mark)
            .is_none_or(|rest| rest.starts_with(mark))
    }
}

// Only non-null scalar payloads may be made optional: Option<()> and
// nested Options collapse distinct cases in Substrate's tagged Value wire.
macro_rules! canonical_optional {
    ($($ty:ty),+ $(,)?) => {$(
        impl ExportResultScalar for Option<$ty> {
            fn canonical(value: &ValueRef<'_>) -> bool {
                matches!(value, ValueRef::Null) || <$ty as ExportResultScalar>::canonical(value)
            }
        }
    )+};
}

canonical_optional!(i8, i16, i32, i64, u8, u16, u32, u64, f32, f64, bool, String);

struct WireResult<T, E>(Result<T, E>);

impl<T: ExportResultScalar, E: ExportResultScalar> Schema for WireResult<T, E> {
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
pub fn call_export_result<A: Schema, T: ExportResultScalar, E: ExportResultScalar>(
    mod_id: &str,
    name: &str,
    args: &A,
) -> Option<Result<T, E>> {
    super::interop::call_export::<A, WireResult<T, E>>(mod_id, name, args).map(|wire| wire.0)
}

#[cfg(test)]
mod tests;
