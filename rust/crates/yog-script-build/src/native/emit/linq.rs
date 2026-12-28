//! Rust rendering of proven primitive sequence queries. Borrow the existing
//! storage and let rustc/LLVM lower slice equality to optimized comparison.
use super::{Result, Scope, collection_scalar, expression, ident};
use yog_script_analyze::{
    EXACT_I32_AVERAGE_INPUT_LIMIT, PipelineTerminal, PrimitiveLinq, PrimitiveLinqOperation,
    PrimitivePipeline, PrimitiveStage, Type, Types, ValueSequence, ValueSequenceEqual, WindowKind,
    ast::{Expr, ExprKind},
};

pub(super) fn emit(plan: PrimitiveLinq<'_>) -> Result<String> {
    if !matches!(
        plan.element,
        Type::U8 | Type::I32 | Type::I64 | Type::Bool | Type::F32 | Type::F64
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
            if matches!(plan.element, Type::U8 | Type::I32 | Type::I64 | Type::Bool) =>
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
pub(super) fn detached_array(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    if types.value_window(value).is_some_and(|p| {
        scope.record_name(&p.element).is_some() && matches!(p.terminal, PipelineTerminal::ToArray)
    }) {
        return true;
    }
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

/// Borrow one contiguous slice and retain its compile-time direction.
struct WindowSource {
    name: String,
    reversed: bool,
}

impl WindowSource {
    fn iterator(&self) -> String {
        let direction = if self.reversed { ".rev()" } else { "" };
        format!("({}).iter(){direction}.copied()", self.name)
    }

    fn cardinality_or_copy(&self, terminal: &PipelineTerminal<'_>) -> Option<String> {
        let source = &self.name;
        Some(match terminal {
            PipelineTerminal::Count => {
                format!("i32::try_from({source}.len()).expect(\"LINQ count exceeds i32\")")
            }
            PipelineTerminal::LongCount => {
                format!("i64::try_from({source}.len()).expect(\"LINQ count exceeds i64\")")
            }
            PipelineTerminal::Any => format!("!{source}.is_empty()"),
            PipelineTerminal::ToArray if self.reversed => {
                format!("{}.collect::<Vec<_>>()", self.iterator())
            }
            PipelineTerminal::ToArray => format!("{source}.to_vec()"),
            PipelineTerminal::First | PipelineTerminal::Last => {
                let last = matches!(terminal, PipelineTerminal::Last) != self.reversed;
                let end = if last { "last" } else { "first" };
                format!("*{source}.{end}().expect(\"the sequence has no items\")")
            }
            PipelineTerminal::Single => format!(
                "match &({source})[..] {{ [value] => *value, [] => panic!(\"the sequence has no items\"), _ => panic!(\"the sequence has more than one item\") }}"
            ),
            PipelineTerminal::FirstOrDefault | PipelineTerminal::LastOrDefault => {
                let last = matches!(terminal, PipelineTerminal::LastOrDefault) != self.reversed;
                let end = if last { "last" } else { "first" };
                format!("{source}.{end}().copied()")
            }
            PipelineTerminal::SingleOrDefault => format!(
                "match &({source})[..] {{ [value] => Some(*value), [] => None, _ => panic!(\"the sequence has more than one item\") }}"
            ),
            PipelineTerminal::Min(Type::U8) | PipelineTerminal::Max(Type::U8) => {
                let method = if matches!(terminal, PipelineTerminal::Min(_)) {
                    "min"
                } else {
                    "max"
                };
                format!("{source}.iter().copied().{method}().expect(\"the sequence has no items\")")
            }
            _ => return None,
        })
    }
}

/// Two borrowed record windows can compare without materializing either.
/// The physical order is sufficient when orientations agree. Otherwise
/// compare the logical iterator order. Generated record Eq is total and
/// effect-free (including boxed floating-point equality).
pub(super) fn emit_value_sequence_equal(
    plan: ValueSequenceEqual<'_>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if !scope.proven_record(&plan.element) {
        return Err("native record SequenceEqual requires generated structural equality".into());
    }
    let (left, left_reversed) = value_sequence_slice(plan.left, types, scope)?;
    let (right, right_reversed) = value_sequence_slice(plan.right, types, scope)?;
    let result = if left_reversed == right_reversed {
        "ys_left == ys_right"
    } else if left_reversed {
        "ys_left.len() == ys_right.len() && ys_left.iter().rev().eq(ys_right.iter())"
    } else {
        "ys_left.len() == ys_right.len() && ys_left.iter().eq(ys_right.iter().rev())"
    };
    Ok(format!(
        "{{ let ys_left = {left}; let ys_right = {right}; {result} }}"
    ))
}

fn value_sequence_slice(
    plan: ValueSequence<'_>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<(String, bool)> {
    let source = local(plan.source)?;
    let (window, prefix) = window_prefix(source, plan.stages.into_iter(), types, scope)?;
    // Locally scope the existing window names so left and right can both
    // use them. The returned borrow refers to the original sequence.
    let slice = format!("&({})[..]", window.name);
    let slice = if prefix.is_empty() {
        slice
    } else {
        format!("{{ {prefix} {slice} }}")
    };
    Ok((slice, window.reversed))
}

/// The bundled nullable terminals retain the exact selected value or None.
pub(super) fn nullable_terminal(terminal: &PipelineTerminal<'_>) -> bool {
    matches!(
        terminal,
        PipelineTerminal::FirstOrDefault
            | PipelineTerminal::LastOrDefault
            | PipelineTerminal::SingleOrDefault
            | PipelineTerminal::ElementAtOrDefault(_)
    )
}

/// A proven generated Copy record only needs the same borrowed window and
/// terminal rendering as primitives. Exact record equality consumes the
/// same borrowed window without a callback or intermediate storage.
pub(super) fn emit_value_window(
    plan: yog_script_analyze::ValueWindow<'_>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if matches!(plan.terminal, PipelineTerminal::Contains { .. })
        && !scope.proven_record(&plan.element)
    {
        return Err("native record Contains requires generated structural equality".into());
    }
    if nullable_terminal(&plan.terminal) && !scope.proven_record(&plan.element) {
        return Err("native nullable record window requires a proven Copy record".into());
    }
    if matches!(
        plan.terminal,
        PipelineTerminal::ElementAt(_)
            | PipelineTerminal::ElementAtOrDefault(_)
            | PipelineTerminal::Contains { .. }
    ) {
        return emit_pipeline(
            PrimitivePipeline {
                source: plan.source,
                stages: plan.stages,
                terminal: plan.terminal,
            },
            types,
            scope,
        );
    }
    let source = local(plan.source)?;
    let (window, prefix) = window_prefix(source, plan.stages.into_iter(), types, scope)?;
    let result = window
        .cardinality_or_copy(&plan.terminal)
        .ok_or("unsupported native value window terminal")?;
    Ok(if prefix.is_empty() {
        result
    } else {
        format!("{{ {prefix} {result} }}")
    })
}

/// Initial contiguous stages slice the existing storage directly, including
/// suffix windows and direction changes; the remaining adapters are fused.
pub(super) fn emit_pipeline(
    mut plan: PrimitivePipeline<'_>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let source = local(plan.source)?;
    let window = plan
        .stages
        .iter()
        .take_while(|stage| stage.contiguous())
        .count();
    let (source, prefix) = window_prefix(source, plan.stages.drain(..window), types, scope)?;
    if plan.stages.is_empty()
        && let PipelineTerminal::Contains { value, element } = &plan.terminal
    {
        let value = expression(value, types, scope)?;
        let name = &source.name;
        let result = if matches!(element, Type::F32 | Type::F64) {
            let scalar = collection_scalar::scalar(element)?;
            format!(
                "let ys_needle: {scalar} = {value}; if ys_needle.is_nan() {{ ({name}).iter().any(|item| item.is_nan()) }} else {{ let bits = ys_needle.to_bits(); ({name}).iter().any(|item| item.to_bits() == bits) }}"
            )
        } else {
            format!("({name}).contains(&({value}))")
        };
        return Ok(
            if prefix.is_empty() && !matches!(element, Type::F32 | Type::F64) {
                result
            } else {
                format!("{{ {prefix} {result} }}")
            },
        );
    }
    if plan.stages.is_empty()
        && let PipelineTerminal::ElementAt(index) = &plan.terminal
    {
        let index = expression(index, types, scope)?;
        let name = &source.name;
        let access = if source.reversed {
            format!("{name}.len().checked_sub(ys_index + 1).and_then(|i| {name}.get(i))")
        } else {
            format!("{name}.get(ys_index)")
        };
        return Ok(format!(
            "{{ {prefix} let ys_index = usize::try_from({index}).ok().expect(\"the sequence has no items\"); *{access}.expect(\"the sequence has no items\") }}"
        ));
    }
    if plan.stages.is_empty()
        && let PipelineTerminal::ElementAtOrDefault(index) = &plan.terminal
    {
        let index = expression(index, types, scope)?;
        let name = &source.name;
        let access = if source.reversed {
            format!("{name}.len().checked_sub(ys_index + 1).and_then(|i| {name}.get(i))")
        } else {
            format!("{name}.get(ys_index)")
        };
        let result =
            format!("usize::try_from({index}).ok().and_then(|ys_index| {access}.copied())");
        return Ok(if prefix.is_empty() {
            result
        } else {
            format!("{{ {prefix} {result} }}")
        });
    }
    if plan.stages.is_empty()
        && (window != 0
            || matches!(
                plan.terminal,
                PipelineTerminal::Last
                    | PipelineTerminal::First
                    | PipelineTerminal::Single
                    | PipelineTerminal::FirstOrDefault
                    | PipelineTerminal::LastOrDefault
                    | PipelineTerminal::SingleOrDefault
                    | PipelineTerminal::Min(Type::U8)
                    | PipelineTerminal::Max(Type::U8)
            ))
        && let Some(result) = source.cardinality_or_copy(&plan.terminal)
    {
        return Ok(if prefix.is_empty() {
            result
        } else {
            format!("{{ {prefix} {result} }}")
        });
    }
    let result = emit_terminal(&source, plan.stages, plan.terminal, types, scope)?;
    Ok(if prefix.is_empty() {
        result
    } else {
        format!("{{ {prefix} {result} }}")
    })
}

fn window_prefix<'a>(
    source: String,
    stages: impl Iterator<Item = PrimitiveStage<'a>>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<(WindowSource, String)> {
    let mut reversed = false;
    let mut prefix = String::new();
    for stage in stages {
        if matches!(stage, PrimitiveStage::Reverse) {
            reversed = !reversed;
            continue;
        }
        let (kind, count) = stage.window().expect("only contiguous stages selected");
        if prefix.is_empty() {
            prefix = format!("let ys_window = &({source})[..];");
        }
        let count = window_count(count, types, scope)?;
        let range = match kind.physical(reversed) {
            WindowKind::TakeFront => "..ys_count",
            WindowKind::SkipFront => "ys_count..",
            WindowKind::TakeBack => "ys_window.len()-ys_count..",
            WindowKind::SkipBack => "..ys_window.len()-ys_count",
        };
        prefix.push_str(&format!(
            "let ys_count = ({count}).min(ys_window.len()); let ys_window = &ys_window[{range}];"
        ));
    }
    // A pure reverse still has a named borrowed source for direct terminals.
    if reversed && prefix.is_empty() {
        prefix = format!("let ys_window = &({source})[..];");
    }
    let name = if prefix.is_empty() {
        source
    } else {
        "ys_window".into()
    };
    Ok((WindowSource { name, reversed }, prefix))
}

fn window_count(count: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    Ok(format!(
        "(({}).max(0) as usize)",
        expression(count, types, scope)?
    ))
}

fn iterator_chain(
    source: &WindowSource,
    stages: Vec<PrimitiveStage<'_>>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let mut code = source.iterator();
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
            _ => unreachable!("suffix and reverse are only contiguous prefix stages"),
        };
        let parameter = ident("v", callback.parameter)?;
        let input = collection_scalar::scalar(&callback.input)?;
        let body = callback_expression(callback.parameter, callback.body, types, scope)?;
        let borrow = if borrowed { "&" } else { "" };
        code.push_str(&format!(
            ".{method}(|{borrow}{parameter}: {borrow}{input}| {{ let _ = {parameter}; {body} }})"
        ));
    }
    Ok(code)
}

/// A lambda's own parameter shadows an outer nullable binding. Other
/// proven scalar captures keep the enclosing Option and narrowing.
fn callback_expression(
    parameter: &str,
    body: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if scope.nullable_values.contains_key(parameter) {
        let mut inner = scope.clone();
        inner.nullable_values.remove(parameter);
        expression(body, types, &inner)
    } else {
        expression(body, types, scope)
    }
}

fn emit_terminal(
    source: &WindowSource,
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
    let source = &source.name;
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
            let body = callback_expression(callback.parameter, callback.body, types, scope)?;
            format!("{code}.all(|{parameter}: {input}| {{ let _ = {parameter}; {body} }})")
        }
        PipelineTerminal::Contains { value, element } => {
            let value = expression(value, types, scope)?;
            let scalar = collection_scalar::scalar(&element)?;
            let equal = if matches!(element, Type::F32 | Type::F64) {
                collection_scalar::float_equality("item", "ys_needle")
            } else {
                "item == ys_needle".into()
            };
            format!("{{ let ys_needle: {scalar} = {value}; {code}.any(|item| {equal}) }}")
        }
        PipelineTerminal::First => format!("{code}.next().expect(\"the sequence has no items\")"),
        PipelineTerminal::Last => format!("{code}.last().expect(\"the sequence has no items\")"),
        PipelineTerminal::Single => format!(
            "{{ let mut ys_iter = {code}; let ys_one = ys_iter.next().expect(\"the sequence has no items\"); assert!(ys_iter.next().is_none(), \"the sequence has more than one item\"); ys_one }}"
        ),
        PipelineTerminal::FirstOrDefault => format!("{code}.next()"),
        PipelineTerminal::LastOrDefault => format!("{code}.last()"),
        PipelineTerminal::SingleOrDefault => format!(
            "{{ let mut ys_iter = {code}; let ys_one = ys_iter.next(); assert!(ys_one.is_none() || ys_iter.next().is_none(), \"the sequence has more than one item\"); ys_one }}"
        ),
        PipelineTerminal::ElementAt(index) => {
            let index = expression(index, types, scope)?;
            format!(
                "{{ let ys_index = usize::try_from({index}).ok().expect(\"the sequence has no items\"); {code}.nth(ys_index).expect(\"the sequence has no items\") }}"
            )
        }
        PipelineTerminal::ElementAtOrDefault(index) => {
            let index = expression(index, types, scope)?;
            format!("usize::try_from({index}).ok().and_then(|ys_index| {code}.nth(ys_index))")
        }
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
        PipelineTerminal::Min(ty) => emit_extremum(&code, &ty, "min")?,
        PipelineTerminal::Max(ty) => emit_extremum(&code, &ty, "max")?,
        PipelineTerminal::Average { element, result } => {
            emit_average(&code, source, &element, &result)?
        }
        PipelineTerminal::ToArray => format!("{code}.collect::<Vec<_>>()"),
    })
}

/// Match the bundled natural order rather than IEEE min/max: NaNs are
/// equal and high, negative zero sorts before positive zero, and the
/// first item wins a tie (including the original NaN payload).
fn emit_extremum(code: &str, ty: &Type, method: &str) -> Result<String> {
    let scalar = collection_scalar::scalar(ty)?;
    let selection = match (ty, method) {
        (Type::I32 | Type::I64 | Type::Bool, _) => format!("{code}.{method}()"),
        (Type::F32 | Type::F64, "min") => format!(
            "{code}.reduce(|a: {scalar}, b: {scalar}| if b < a \
             || (a == 0.0 && b == 0.0 && b.is_sign_negative() && !a.is_sign_negative()) \
             || (a.is_nan() && !b.is_nan()) {{ b }} else {{ a }})"
        ),
        (Type::F32 | Type::F64, "max") => format!(
            "{code}.reduce(|a: {scalar}, b: {scalar}| if b > a \
             || (a == 0.0 && b == 0.0 && a.is_sign_negative() && !b.is_sign_negative()) \
             || (!a.is_nan() && b.is_nan()) {{ b }} else {{ a }})"
        ),
        _ => return Err("unsupported native LINQ extremum type".into()),
    };
    Ok(format!("{selection}.expect(\"the sequence has no items\")"))
}

/// Average in the bundled JVM library widens every input to f64 and
/// performs the sequential compensated sum with simple-sum recovery
/// for infinities. No integer overflow or reassociation is introduced.
fn emit_average(code: &str, source: &str, element: &Type, result: &Type) -> Result<String> {
    let compensated = compensated_average(code, element, result)?;
    if element != &Type::I32 {
        return Ok(compensated);
    }
    // A checked pipeline yields at most one i32 per input. The exact
    // branch can use vectorizable integer accumulation and a single
    // floating division. Longer inputs retain the original compensation.
    Ok(format!(
        "if ({source}).len() <= {EXACT_I32_AVERAGE_INPUT_LIMIT} {{ \
         let (ys_sum, ys_count) = {code}.fold((0i64, 0u64), |(sum, count), item| \
         (sum + i64::from(item), count + 1)); \
         assert!(ys_count != 0, \"the sequence has no items\"); \
         (ys_sum as f64) / (ys_count as f64) \
         }} else {compensated}"
    ))
}

fn compensated_average(code: &str, element: &Type, result: &Type) -> Result<String> {
    let input = if element == &Type::F64 {
        ""
    } else {
        "let ys_item = ys_item as f64;"
    };
    let cast = match result {
        Type::F32 => " as f32",
        Type::F64 => "",
        _ => return Err("unsupported native LINQ average result".into()),
    };
    Ok(format!(
        "{{ let mut ys_sum = 0.0f64; let mut ys_error = 0.0f64; \
         let mut ys_simple = 0.0f64; let mut ys_count = 0.0f64; \
         for ys_item in {code} {{ {input} \
         ys_count += 1.0; let ys_delta = ys_item - ys_error; \
         let ys_next = ys_sum + ys_delta; ys_error = (ys_next - ys_sum) - ys_delta; \
         ys_sum = ys_next; ys_simple += ys_item; }} \
         assert!(ys_count != 0.0, \"the sequence has no items\"); \
         let ys_total = ys_sum - ys_error; \
         ((if ys_total.is_nan() && ys_simple.is_infinite() {{ ys_simple }} else {{ ys_total }}) / ys_count){cast} }}"
    ))
}

/// A checked sum must preserve the first failing intermediate addition. Emit
/// one scalar loop rather than building Vecs or widening/reassociating the
/// reduction. Each stage has its own lexical callback scope.
fn emit_sum(
    source: &WindowSource,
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
    let iterator = source.iterator();
    let mut code = format!("{{ let mut ys_sum = {initial}; for ys_item in {iterator} {{");
    for stage in stages {
        let (callback, filter) = match stage {
            PrimitiveStage::Filter(callback) => (callback, true),
            PrimitiveStage::Map(callback) => (callback, false),
            _ => unreachable!("only straight-line filters and maps use the explicit sum loop"),
        };
        let parameter = ident("v", callback.parameter)?;
        let input = collection_scalar::scalar(&callback.input)?;
        let body = callback_expression(callback.parameter, callback.body, types, scope)?;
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
