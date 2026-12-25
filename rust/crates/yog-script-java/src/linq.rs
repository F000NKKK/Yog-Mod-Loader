//! JVM rendering of the checked array query plan; no language decisions here.
use super::Gen;
use yog_script_analyze::{
    PipelineTerminal, PrimitiveLinqOperation, PrimitivePipeline, PrimitiveStage, SequenceStorage,
    Type,
    ast::{Arg, Expr},
};

impl Gen<'_> {
    pub(crate) fn array_linq(
        &mut self,
        call: &Expr,
        callee: &Expr,
        args: &[Arg],
    ) -> Option<String> {
        if let Some(query) = self.primitive_array_pipeline(call) {
            return Some(query);
        }
        let plan = self.types.primitive_linq(call, callee, args)?;
        if plan.storage != SequenceStorage::Array {
            return None;
        }
        let used = self.types.method(call)?;
        // A source type hiding the runtime owner also disables this substitution.
        if self.index.place(used.owner.as_deref()?, 0) != "dev.yog.script.linq.Enumerable" {
            return None;
        }
        let source = self.raw_linq_array(plan.source);
        Some(match plan.operation {
            PrimitiveLinqOperation::Count => format!("({source}).length"),
            PrimitiveLinqOperation::LongCount => format!("((long) ({source}).length)"),
            PrimitiveLinqOperation::Any => format!("(({source}).length != 0)"),
            PrimitiveLinqOperation::ToArray => format!("({source}).clone()"),
            PrimitiveLinqOperation::SequenceEqual(other, SequenceStorage::Array) => {
                let right = self.raw_linq_array(other);
                // The old array view rejects null. Arrays.equals alone would accept it.
                format!(
                    "java.util.Arrays.equals(java.util.Objects.requireNonNull({source}), java.util.Objects.requireNonNull({right}))"
                )
            }
            PrimitiveLinqOperation::SequenceEqual(_, _) => return None,
        })
    }
}

impl Gen<'_> {
    /// Use the JVM's primitive streams where every checked stage has a
    /// primitive target. Unsupported stages use the ordinary generic LINQ
    /// implementation in full, with no partially emitted conversion.
    fn primitive_array_pipeline(&mut self, call: &Expr) -> Option<String> {
        let plan = self.types.primitive_pipeline(call)?;
        if self
            .index
            .place(self.types.method(call)?.owner.as_deref()?, 0)
            != "dev.yog.script.linq.Enumerable"
        {
            return None;
        }
        let Type::Array(item, 1) = self.types.of(plan.source)? else {
            return None;
        };
        if let Some(cardinality) = self.window_cardinality(&plan) {
            return Some(cardinality);
        }
        primitive_stream(item)?;
        // Validate every result before rendering any source or callback.
        for stage in &plan.stages {
            if let PrimitiveStage::Map(callback) = stage {
                primitive_stream(self.types.of(callback.body)?)?;
            }
        }
        let source = self.raw_linq_array(plan.source);
        let mut code = format!("java.util.Arrays.stream({source})");
        for stage in plan.stages {
            match stage {
                PrimitiveStage::Filter(callback) => {
                    let lambda = self.expr(callback.lambda);
                    code.push_str(&format!(".filter({lambda})"));
                }
                PrimitiveStage::Take(count) => {
                    let count = self.expr(count);
                    code.push_str(&format!(".limit(java.lang.Math.max(0, {count}))"));
                }
                PrimitiveStage::Skip(count) => {
                    let count = self.expr(count);
                    code.push_str(&format!(".skip(java.lang.Math.max(0, {count}))"));
                }
                PrimitiveStage::TakeWhile(callback) => {
                    let lambda = self.expr(callback.lambda);
                    code.push_str(&format!(".takeWhile({lambda})"));
                }
                PrimitiveStage::SkipWhile(callback) => {
                    let lambda = self.expr(callback.lambda);
                    code.push_str(&format!(".dropWhile({lambda})"));
                }
                PrimitiveStage::Map(callback) => {
                    let target = self.types.of(callback.body)?;
                    let method = if target == &callback.input {
                        "map"
                    } else {
                        primitive_stream(target)?
                    };
                    let lambda = self.expr(callback.lambda);
                    code.push_str(&format!(".{method}({lambda})"));
                }
            }
        }
        Some(match plan.terminal {
            PipelineTerminal::Count => format!("java.lang.Math.toIntExact({code}.count())"),
            PipelineTerminal::LongCount => format!("{code}.count()"),
            PipelineTerminal::Any => format!("{code}.findFirst().isPresent()"),
            PipelineTerminal::All(callback) => {
                format!("{code}.allMatch({})", self.expr(callback.lambda))
            }
            PipelineTerminal::First => format!(
                "{code}.findFirst().orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\"))"
            ),
            PipelineTerminal::Sum(ty) => match ty {
                Type::I32 => format!("{code}.reduce(0, java.lang.Math::addExact)"),
                Type::I64 => format!("{code}.reduce(0L, java.lang.Math::addExact)"),
                Type::F64 => format!("{code}.reduce(0.0d, java.lang.Double::sum)"),
                _ => return None,
            },
            PipelineTerminal::ToArray => format!("{code}.toArray()"),
        })
    }
    /// A chain of count-only windows neither visits nor changes items.
    /// Its cardinality is an exact scalar expression, even for JVM arrays
    /// without a matching primitive stream (bool and f32).
    fn window_cardinality(&mut self, plan: &PrimitivePipeline<'_>) -> Option<String> {
        if !plan.stages.is_empty()
            && matches!(
                plan.terminal,
                PipelineTerminal::Count | PipelineTerminal::LongCount | PipelineTerminal::Any
            )
            && plan
                .stages
                .iter()
                .all(|stage| matches!(stage, PrimitiveStage::Take(_) | PrimitiveStage::Skip(_)))
        {
            let source = self.raw_linq_array(plan.source);
            let mut length = format!("({source}).length");
            for stage in &plan.stages {
                length = match stage {
                    PrimitiveStage::Take(count) => format!(
                        "java.lang.Math.min({length}, java.lang.Math.max(0, {}))",
                        self.expr(count)
                    ),
                    PrimitiveStage::Skip(count) => format!(
                        "java.lang.Math.max(0, {length} - java.lang.Math.max(0, {}))",
                        self.expr(count)
                    ),
                    _ => unreachable!("only count windows were selected"),
                };
            }
            return Some(match plan.terminal {
                PipelineTerminal::Count => length,
                PipelineTerminal::LongCount => format!("((long) {length})"),
                PipelineTerminal::Any => format!("({length} != 0)"),
                _ => unreachable!("only cardinality terminals were selected"),
            });
        }
        None
    }
}

/// A checked stream result can be materialized as an exact JVM primitive
/// array, without boxing; f32 and bool have no matching Java Stream class.
fn primitive_stream(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::I32 => Some("mapToInt"),
        Type::I64 => Some("mapToLong"),
        Type::F64 => Some("mapToDouble"),
        _ => None,
    }
}
