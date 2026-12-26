//! The native owned/borrowed collection scalar domain is separate from
//! the provider wire ABI and flat-array-only byte support.
use super::{Result, Type, numeric_type};

pub(super) fn scalar(ty: &Type) -> Result<&'static str> {
    match ty {
        Type::F32 => Ok("f32"),
        _ => numeric_type(ty),
    }
}

/// Boxed System collection equality: exact zero encodings, one NaN
/// equivalence class. Scalar arithmetic comparisons are not affected.
pub(in crate::native) fn float_equality(left: &str, right: &str) -> String {
    float_comparison(left, right, "||", "&&")
}

pub(super) fn float_lane_equality(left: &str, right: &str) -> String {
    float_comparison(left, right, "|", "&")
}

fn float_comparison(left: &str, right: &str, any: &str, both: &str) -> String {
    format!(
        "({left}.to_bits() == {right}.to_bits()) {any} ({left}.is_nan() {both} {right}.is_nan())"
    )
}

/// Hash the canonical representation, without retaining observable order
/// or constructing a boxed float key. All input expressions are evaluated
/// exactly once, including calls with side effects.
pub(in crate::native) fn key_expression(ty: &Type, value: &str) -> String {
    let canonical = match ty {
        Type::F32 => "0x7fc00000u32",
        Type::F64 => "0x7ff8000000000000u64",
        _ => return value.to_owned(),
    };
    format!(
        "{{ let bits_key = {value}; if bits_key.is_nan() {{ {canonical} }} else {{ bits_key.to_bits() }} }}"
    )
}
