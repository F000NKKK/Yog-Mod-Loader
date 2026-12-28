//! Strict scalar Result replies from native exports. The wire is the existing
//! Substrate Data tagged map, not a second result protocol.
use yog_data::{
    Reader, Schema, Shape, Value, ValueRef,
    schema::{RESULT_ERR, RESULT_OK},
};

/// Canonical scalar payloads of a native export Result.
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

/// A checked scalar Result reply; None is transport failure, not a Rust Err.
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
