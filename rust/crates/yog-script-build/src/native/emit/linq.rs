//! Rust rendering of proven primitive sequence queries. Borrow the existing
//! storage and let rustc/LLVM lower slice equality to optimized comparison.
use super::{Result, collection_scalar, ident};
use yog_script_analyze::{
    PrimitiveLinq, PrimitiveLinqOperation, Type,
    ast::{Expr, ExprKind},
};

pub(super) fn emit(plan: PrimitiveLinq<'_>) -> Result<String> {
    if !matches!(
        plan.element,
        Type::I32 | Type::I64 | Type::Bool | Type::F32 | Type::F64
    ) {
        return Err("unsupported native LINQ element type".into());
    }
    let source = local(plan.source)?;
    match plan.operation {
        PrimitiveLinqOperation::Count => Ok(format!(
            "i32::try_from(({source}).len()).expect(\"LINQ count exceeds i32\")"
        )),
        PrimitiveLinqOperation::LongCount => Ok(format!(
            "i64::try_from(({source}).len()).expect(\"LINQ count exceeds i64\")"
        )),
        PrimitiveLinqOperation::Any => Ok(format!("!({source}).is_empty()")),
        PrimitiveLinqOperation::ToArray => Ok(format!("({source}).to_vec()")),
        PrimitiveLinqOperation::SequenceEqual(other, _)
            if matches!(plan.element, Type::I32 | Type::I64 | Type::Bool) =>
        {
            let right = local(other)?;
            Ok(format!("({source})[..] == ({right})[..]"))
        }
        PrimitiveLinqOperation::SequenceEqual(other, _)
            if matches!(plan.element, Type::F32 | Type::F64) =>
        {
            let right = local(other)?;
            // Existing JVM boxed equality: all NaNs are equal,
            // the two zero encodings are distinct. Rust PartialEq differs.
            Ok(float_sequence_equal(&source, &right, &plan.element))
        }
        _ => Err("native LINQ terminal is not implemented for this type".into()),
    }
}

/// Keep the scalar early exit for short slices and a mismatch at the
/// first item. The fixed-size reduction has no branch between lanes,
/// allowing LLVM to select the available SIMD width without intrinsics,
/// alignment assumptions or unsafe casts. Stop at the first failed block.
fn float_sequence_equal(source: &str, right: &str, element: &Type) -> String {
    // One 64-byte block of each supported binary floating representation.
    let lanes = if element == &Type::F32 { 16 } else { 8 };
    let equal = collection_scalar::float_equality("a", "b");
    let first = collection_scalar::float_equality("left[0]", "right[0]");
    let lane_equal = collection_scalar::float_lane_equality("a", "b");
    format!(
        "{{ let left = &({source})[..]; let right = &({right})[..]; \
         if left.len() != right.len() {{ false }} \
         else if left.len() < {lanes} {{ left.iter().zip(right).all(|(a, b)| {equal}) }} \
         else if !({first}) {{ false }} \
         else {{ let (left_blocks, left_tail) = left.as_chunks::<{lanes}>(); \
         let (right_blocks, right_tail) = right.as_chunks::<{lanes}>(); \
         left_blocks.iter().zip(right_blocks).all(|(x, y)| \
         x.iter().zip(y).fold(true, |same, (a, b)| same & ({lane_equal}))) \
         && left_tail.iter().zip(right_tail).all(|(a, b)| {equal}) }} }}"
    )
}

/// The checked plan already excluded arbitrary conversions. Name its original
/// local array, rather than emitting the JVM's interface-view conversion.
fn local(value: &Expr) -> Result<String> {
    let ExprKind::Ident(name) = &value.kind else {
        return Err("native LINQ plan needs a local array".into());
    };
    ident("v", name)
}

/// This terminal always creates a detached copy, even when the input is borrowed.
pub(super) fn detached_array(value: &Expr, types: &yog_script_analyze::Types) -> bool {
    let ExprKind::Call { callee, args } = &value.kind else {
        return false;
    };
    types
        .primitive_linq(value, callee, args)
        .is_some_and(|plan| matches!(plan.operation, PrimitiveLinqOperation::ToArray))
}
