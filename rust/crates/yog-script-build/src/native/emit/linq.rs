//! Rust rendering of proven primitive sequence queries. Borrow the existing
//! storage and let rustc/LLVM lower slice equality to optimized comparison.
use super::{Result, Scope, collection_scalar, expression, ident};
use yog_script_analyze::{
    PipelineTerminal, PrimitiveLinq, PrimitiveLinqOperation, PrimitivePipeline, PrimitiveStage,
    Type, Types,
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
    if types
        .primitive_pipeline(value)
        .is_some_and(|p| p.terminal == PipelineTerminal::ToArray)
    {
        return true;
    }
    let ExprKind::Call { callee, args } = &value.kind else {
        return false;
    };
    types
        .primitive_linq(value, callee, args)
        .is_some_and(|plan| matches!(plan.operation, PrimitiveLinqOperation::ToArray))
}

/// Each iterator adapter is monomorphized into the consumer. Only ToArray
/// materializes results; Count, LongCount and Any allocate nothing.
pub(super) fn emit_pipeline(
    plan: PrimitivePipeline<'_>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let source = local(plan.source)?;
    let mut code = format!("({source}).iter().copied()");
    for stage in plan.stages {
        let (callback, filter) = match stage {
            PrimitiveStage::Filter(callback) => (callback, true),
            PrimitiveStage::Map(callback) => (callback, false),
        };
        let parameter = ident("v", callback.parameter)?;
        let input = collection_scalar::scalar(&callback.input)?;
        let body = expression(callback.body, types, scope)?;
        if filter {
            code.push_str(&format!(
                ".filter(|&{parameter}: &{input}| {{ let _ = {parameter}; {body} }})"
            ));
        } else {
            code.push_str(&format!(
                ".map(|{parameter}: {input}| {{ let _ = {parameter}; {body} }})"
            ));
        }
    }
    Ok(match plan.terminal {
        PipelineTerminal::Count => {
            // Each filter/map yields at most one element per input. On a
            // slice that fits i32 the reduction cannot overflow, so LLVM
            // can use the narrower SIMD accumulator. Keep the wide checked
            // path for an arbitrary host-supplied slice.
            format!(
                "{{ let ys_iter = {code}; if ({source}).len() <= i32::MAX as usize {{ \
                 ys_iter.fold(0i32, |count, _| count.wrapping_add(1)) \
                 }} else {{ i32::try_from(ys_iter.count()).expect(\"LINQ count exceeds i32\") }} }}"
            )
        }
        PipelineTerminal::LongCount => {
            format!("i64::try_from({code}.count()).expect(\"LINQ count exceeds i64\")")
        }
        PipelineTerminal::Any => format!("{code}.next().is_some()"),
        PipelineTerminal::ToArray => format!("{code}.collect::<Vec<_>>()"),
    })
}
