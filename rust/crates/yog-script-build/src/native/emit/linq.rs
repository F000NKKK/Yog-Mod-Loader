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
        .is_some_and(|p| matches!(p.terminal, PipelineTerminal::ToArray))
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

/// Each iterator adapter is monomorphized into the consumer. Initial
/// contiguous windows slice the existing storage directly, and only ToArray
/// materializes results; scalar terminals allocate nothing.
pub(super) fn emit_pipeline(
    mut plan: PrimitivePipeline<'_>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let source = local(plan.source)?;
    let mut prefix = String::new();
    let window = plan
        .stages
        .iter()
        .take_while(|stage| matches!(stage, PrimitiveStage::Take(_) | PrimitiveStage::Skip(_)))
        .count();
    let source = if window == 0 {
        source
    } else {
        prefix = format!("let ys_window = &({source})[..];");
        for stage in plan.stages.drain(..window) {
            let (count, take) = match stage {
                PrimitiveStage::Take(count) => (count, true),
                PrimitiveStage::Skip(count) => (count, false),
                _ => unreachable!("only initial count windows were selected"),
            };
            let count = window_count(count, types, scope)?;
            let range = if take { "..ys_count" } else { "ys_count.." };
            prefix.push_str(&format!("let ys_count = ({count}).min(ys_window.len()); let ys_window = &ys_window[{range}];"));
        }
        "ys_window".into()
    };
    let result = if plan.stages.is_empty() && window != 0 {
        match &plan.terminal {
            PipelineTerminal::Count => {
                format!("i32::try_from({source}.len()).expect(\"LINQ count exceeds i32\")")
            }
            PipelineTerminal::LongCount => {
                format!("i64::try_from({source}.len()).expect(\"LINQ count exceeds i64\")")
            }
            PipelineTerminal::Any => format!("!{source}.is_empty()"),
            PipelineTerminal::ToArray => format!("{source}.to_vec()"),
            PipelineTerminal::First => {
                format!("*{source}.first().expect(\"the sequence has no items\")")
            }
            _ => emit_terminal(&source, plan.stages, plan.terminal, types, scope)?,
        }
    } else {
        emit_terminal(&source, plan.stages, plan.terminal, types, scope)?
    };
    Ok(if prefix.is_empty() {
        result
    } else {
        format!("{{ {prefix} {result} }}")
    })
}

fn window_count(count: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    Ok(format!(
        "(({}).max(0) as usize)",
        expression(count, types, scope)?
    ))
}

fn iterator_chain(
    source: &str,
    stages: Vec<PrimitiveStage<'_>>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let mut code = format!("({source}).iter().copied()");
    for stage in stages {
        let (callback, method, borrowed) = match stage {
            PrimitiveStage::Filter(callback) => (callback, "filter", true),
            PrimitiveStage::Map(callback) => (callback, "map", false),
            PrimitiveStage::TakeWhile(callback) => (callback, "take_while", true),
            PrimitiveStage::SkipWhile(callback) => (callback, "skip_while", true),
            PrimitiveStage::Take(count) => {
                code.push_str(&format!(".take({})", window_count(count, types, scope)?));
                continue;
            }
            PrimitiveStage::Skip(count) => {
                code.push_str(&format!(".skip({})", window_count(count, types, scope)?));
                continue;
            }
        };
        let parameter = ident("v", callback.parameter)?;
        let input = collection_scalar::scalar(&callback.input)?;
        let body = expression(callback.body, types, scope)?;
        let borrow = if borrowed { "&" } else { "" };
        code.push_str(&format!(
            ".{method}(|{borrow}{parameter}: {borrow}{input}| {{ let _ = {parameter}; {body} }})"
        ));
    }
    Ok(code)
}

fn emit_terminal(
    source: &str,
    stages: Vec<PrimitiveStage<'_>>,
    terminal: PipelineTerminal<'_>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if let PipelineTerminal::Sum(ty) = &terminal
        && stages
            .iter()
            .all(|stage| matches!(stage, PrimitiveStage::Filter(_) | PrimitiveStage::Map(_)))
    {
        return emit_sum(source, stages, ty, types, scope);
    }
    let code = iterator_chain(source, stages, types, scope)?;
    Ok(match terminal {
        PipelineTerminal::Count => {
            // Each stage yields at most one item per input, including
            // Take/Skip. Keep the wide checked path for arbitrary slices.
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
        PipelineTerminal::All(callback) => {
            let parameter = ident("v", callback.parameter)?;
            let input = collection_scalar::scalar(&callback.input)?;
            let body = expression(callback.body, types, scope)?;
            format!("{code}.all(|{parameter}: {input}| {{ let _ = {parameter}; {body} }})")
        }
        PipelineTerminal::First => format!("{code}.next().expect(\"the sequence has no items\")"),
        PipelineTerminal::Sum(ty) => {
            let scalar = collection_scalar::scalar(&ty)?;
            match ty {
                Type::I32 | Type::I64 => format!(
                    "{code}.try_fold(0{scalar}, {scalar}::checked_add).expect(\"LINQ sum overflow\")"
                ),
                Type::F32 | Type::F64 => {
                    format!("{code}.fold(0.0{scalar}, |sum, item| sum + item)")
                }
                _ => return Err("unsupported native LINQ sum type".into()),
            }
        }
        PipelineTerminal::ToArray => format!("{code}.collect::<Vec<_>>()"),
    })
}

/// A checked sum must preserve the first failing intermediate addition. Emit
/// one scalar loop rather than building Vecs or widening/reassociating the
/// reduction. Each stage has its own lexical callback scope.
fn emit_sum(
    source: &str,
    stages: Vec<PrimitiveStage<'_>>,
    result: &Type,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let scalar = collection_scalar::scalar(result)?;
    let (initial, addition) = match result {
        Type::I32 | Type::I64 => (
            format!("0{scalar}"),
            "ys_sum = ys_sum.checked_add(ys_item).expect(\"LINQ sum overflow\");",
        ),
        Type::F32 | Type::F64 => (format!("0.0{scalar}"), "ys_sum += ys_item;"),
        _ => return Err("unsupported native LINQ sum type".into()),
    };
    let mut code =
        format!("{{ let mut ys_sum = {initial}; for ys_item in ({source}).iter().copied() {{");
    for stage in stages {
        let (callback, filter) = match stage {
            PrimitiveStage::Filter(callback) => (callback, true),
            PrimitiveStage::Map(callback) => (callback, false),
            _ => unreachable!("only straight-line filters and maps use the explicit sum loop"),
        };
        let parameter = ident("v", callback.parameter)?;
        let input = collection_scalar::scalar(&callback.input)?;
        let body = expression(callback.body, types, scope)?;
        let evaluated =
            format!("{{ let {parameter}: {input} = ys_item; let _ = {parameter}; {body} }}");
        if filter {
            code.push_str(&format!("if !{evaluated} {{ continue; }}"));
        } else {
            code.push_str(&format!("let ys_item = {evaluated};"));
        }
    }
    code.push_str(&format!("{addition} }} ys_sum }}"));
    Ok(code)
}
