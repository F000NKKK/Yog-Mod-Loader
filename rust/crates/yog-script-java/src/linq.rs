//! JVM rendering of the checked array query plan; no language decisions here.
use super::Gen;
use yog_script_analyze::{
    EXACT_I32_AVERAGE_INPUT_LIMIT, PipelineTerminal, PrimitiveLinqOperation, PrimitivePipeline,
    PrimitiveStage, SequenceStorage, Type, WindowKind,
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
        let source = self.raw_linq_array(plan.source);
        let prefix = plan
            .stages
            .iter()
            .take_while(|stage| stage.contiguous())
            .count();
        // Pure contiguous windows materialize directly from the original
        // array, even when the element has no JVM primitive stream. The
        // checked counts are total; no callback or enumeration is removed.
        if prefix != 0
            && prefix == plan.stages.len()
            && matches!(plan.terminal, PipelineTerminal::ToArray)
        {
            return Some(self.array_window(&source, &plan.stages).copy(&source));
        }
        if prefix == plan.stages.len()
            && matches!(
                plan.terminal,
                PipelineTerminal::First | PipelineTerminal::Last
            )
        {
            let last = matches!(plan.terminal, PipelineTerminal::Last);
            return Some(
                self.array_window(&source, &plan.stages)
                    .element(&source, last),
            );
        }
        if prefix == plan.stages.len() && matches!(plan.terminal, PipelineTerminal::Single) {
            return Some(self.array_window(&source, &plan.stages).single(&source));
        }
        if prefix == plan.stages.len()
            && matches!(
                plan.terminal,
                PipelineTerminal::FirstOrDefault
                    | PipelineTerminal::LastOrDefault
                    | PipelineTerminal::SingleOrDefault
            )
        {
            let window = self.array_window(&source, &plan.stages);
            let index = match plan.terminal {
                PipelineTerminal::FirstOrDefault => "0".into(),
                PipelineTerminal::LastOrDefault => format!("({} - 1)", window.length),
                PipelineTerminal::SingleOrDefault => format!(
                    "dev.yog.script.host.Array.singleWindowIndexOrMissing({})",
                    window.length
                ),
                _ => unreachable!("checked optional element terminal"),
            };
            return Some(format!(
                "dev.yog.script.host.Array.windowElementOrDefault({source}, {}, {}, {}, {index})",
                window.start, window.length, window.reversed
            ));
        }
        if prefix == plan.stages.len()
            && let PipelineTerminal::Contains { value, .. } = &plan.terminal
        {
            let value = self.expr(value);
            let window = self.array_window(&source, &plan.stages);
            return Some(format!(
                "dev.yog.script.host.Array.windowContains({source}, {}, {}, {value})",
                window.start, window.length
            ));
        }
        if prefix == plan.stages.len()
            && let PipelineTerminal::ElementAt(index) = &plan.terminal
        {
            let index = self.expr(index);
            let window = self.array_window(&source, &plan.stages);
            return Some(format!(
                "({source})[dev.yog.script.host.Array.checkedWindowIndex({}, {}, {}, {index})]",
                window.start, window.length, window.reversed
            ));
        }
        if prefix == plan.stages.len()
            && let PipelineTerminal::ElementAtOrDefault(index) = &plan.terminal
        {
            let index = self.expr(index);
            let window = self.array_window(&source, &plan.stages);
            return Some(format!(
                "dev.yog.script.host.Array.windowElementOrDefault({source}, {}, {}, {}, {index})",
                window.start, window.length, window.reversed
            ));
        }
        // A byte array uses unsigned int storage on the JVM. Extrema need
        // neither boxing nor logical reversal: equal byte values have no identity.
        if prefix == plan.stages.len()
            && matches!(
                plan.terminal,
                PipelineTerminal::Min(Type::U8) | PipelineTerminal::Max(Type::U8)
            )
        {
            let window = self.array_window(&source, &plan.stages);
            let name = if matches!(plan.terminal, PipelineTerminal::Min(_)) {
                "min"
            } else {
                "max"
            };
            let stream = format!(
                "java.util.Arrays.stream({source}, {}, {})",
                window.start,
                window.end()
            );
            return stream_extremum(&stream, &Type::U8, name);
        }
        let special = plan.stages[..prefix].iter().any(|stage| {
            matches!(
                stage,
                PrimitiveStage::TakeLast(_) | PrimitiveStage::SkipLast(_) | PrimitiveStage::Reverse
            )
        });
        let (window, prefix) = if special {
            (
                Some(self.array_window(&source, &plan.stages[..prefix])),
                prefix,
            )
        } else {
            (None, 0)
        };
        primitive_stream(item)?;
        // Validate every result before rendering any callback.
        for stage in &plan.stages[prefix..] {
            if let PrimitiveStage::Map(callback) = stage {
                primitive_stream(self.types.of(callback.body)?)?;
            }
        }
        let mut code = window.map_or_else(
            || format!("java.util.Arrays.stream({source})"),
            |window| window.stream(&source),
        );
        for stage in plan.stages.into_iter().skip(prefix) {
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
                _ => unreachable!("suffix and reverse are only contiguous prefix stages"),
            }
        }
        Some(match plan.terminal {
            PipelineTerminal::Count => format!("java.lang.Math.toIntExact({code}.count())"),
            PipelineTerminal::LongCount => format!("{code}.count()"),
            PipelineTerminal::Any => format!("{code}.findFirst().isPresent()"),
            PipelineTerminal::All(callback) => {
                format!("{code}.allMatch({})", self.expr(callback.lambda))
            }
            PipelineTerminal::Contains { value, .. } => format!(
                "dev.yog.script.host.Array.streamContains({code}, {})",
                self.expr(value)
            ),
            PipelineTerminal::First => format!(
                "{code}.findFirst().orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\"))"
            ),
            PipelineTerminal::Last => format!(
                "{code}.reduce(($ysLinqLeft,$ysLinqRight) -> $ysLinqRight).orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\"))"
            ),
            PipelineTerminal::Single => format!(
                "{code}.reduce(($ysLinqLeft,$ysLinqRight) -> {{ throw new java.lang.IllegalStateException(\"the sequence has more than one item\"); }}).orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\"))"
            ),
            PipelineTerminal::FirstOrDefault => {
                format!("dev.yog.script.host.Array.optionalValue({code}.findFirst())")
            }
            PipelineTerminal::LastOrDefault => format!(
                "dev.yog.script.host.Array.optionalValue({code}.reduce(($ysLinqLeft,$ysLinqRight) -> $ysLinqRight))"
            ),
            PipelineTerminal::SingleOrDefault => format!(
                "dev.yog.script.host.Array.optionalValue({code}.reduce(($ysLinqLeft,$ysLinqRight) -> {{ throw new java.lang.IllegalStateException(\"the sequence has more than one item\"); }}))"
            ),
            PipelineTerminal::ElementAt(index) => {
                let index = self.expr(index);
                format!(
                    "{code}.skip(dev.yog.script.host.Array.checkedWindowIndex(0, java.lang.Integer.MAX_VALUE, false, {index})).findFirst().orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\"))"
                )
            }
            PipelineTerminal::ElementAtOrDefault(index) => {
                let index = self.expr(index);
                // Construct the source even for a negative index, as the
                // generic array view does. limit(0) performs no enumeration.
                format!(
                    "{code}.skip(java.lang.Math.max(0, {index})).limit(({index}) < 0 ? 0 : 1).boxed().findFirst().orElse(null)"
                )
            }
            PipelineTerminal::Sum(ty) => match ty {
                Type::I32 => format!("{code}.reduce(0, java.lang.Math::addExact)"),
                Type::I64 => format!("{code}.reduce(0L, java.lang.Math::addExact)"),
                Type::F64 => format!("{code}.reduce(0.0d, java.lang.Double::sum)"),
                _ => return None,
            },
            PipelineTerminal::Min(ty) => stream_extremum(&code, &ty, "min")?,
            PipelineTerminal::Max(ty) => stream_extremum(&code, &ty, "max")?,
            PipelineTerminal::Average { element, result } => {
                stream_average(&code, &source, &element, &result)?
            }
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
            && plan.stages.iter().all(PrimitiveStage::contiguous)
        {
            let source = self.raw_linq_array(plan.source);
            let mut length = format!("({source}).length");
            for stage in &plan.stages {
                if let Some((kind, count)) = stage.window() {
                    let count = self.expr(count);
                    length = window_length(&length, &count, kind);
                }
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

    /// Source and count expressions have already been proved local and
    /// total. Keep a physical start and a separate length so expanding
    /// composed ranges never duplicates the entire previous range.
    fn array_window(&mut self, source: &str, stages: &[PrimitiveStage<'_>]) -> ArrayWindow {
        let mut window = ArrayWindow {
            start: "0".into(),
            length: format!("({source}).length"),
            reversed: false,
        };
        for stage in stages {
            if matches!(stage, PrimitiveStage::Reverse) {
                window.reversed = !window.reversed;
                continue;
            }
            let (kind, count) = stage.window().expect("only contiguous stages selected");
            let kind = kind.physical(window.reversed);
            let count = self.expr(count);
            window.narrow(kind, &count);
        }
        window
    }
}

struct ArrayWindow {
    start: String,
    length: String,
    reversed: bool,
}

impl ArrayWindow {
    fn narrow(&mut self, kind: WindowKind, count: &str) {
        let next_length = window_length(&self.length, count, kind);
        // Both additions are bounded by the previous length, so start +
        // length is always <= the original array length.
        let offset = match kind {
            WindowKind::SkipFront => Some(format!(
                "java.lang.Math.min({}, java.lang.Math.max(0, {count}))",
                self.length
            )),
            WindowKind::TakeBack => Some(format!(
                "java.lang.Math.max(0, {} - java.lang.Math.max(0, {count}))",
                self.length
            )),
            _ => None,
        };
        if let Some(offset) = offset {
            self.start = format!("({} + {offset})", self.start);
        }
        self.length = next_length;
    }

    fn end(&self) -> String {
        format!("({} + {})", self.start, self.length)
    }

    /// Only a checked contiguous window reaches this path. Its element
    /// position is known without walking the sequence or allocating a stream.
    /// The empty branch retains the library exception and is not evaluated
    /// on the successful path.
    fn element(&self, source: &str, last: bool) -> String {
        let index = if last != self.reversed {
            format!("({} - 1)", self.end())
        } else {
            self.start.clone()
        };
        format!(
            "({source})[({} != 0 ? {index} : java.util.OptionalInt.empty().orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\")))]",
            self.length
        )
    }

    /// The one item is independent of direction. Preserve both failure
    /// cases of the generic terminal without boxing or enumerating.
    fn single(&self, source: &str) -> String {
        format!(
            "({source})[({} == 1 ? {} : {} == 0 ? java.util.OptionalInt.empty().orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\")) : java.util.OptionalInt.empty().orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has more than one item\")))]",
            self.length, self.start, self.length
        )
    }

    fn copy(&self, source: &str) -> String {
        let method = if self.reversed {
            "dev.yog.script.host.Array.reverseCopy"
        } else {
            "java.util.Arrays.copyOfRange"
        };
        format!("{method}({source}, {}, {})", self.start, self.end())
    }

    fn stream(&self, source: &str) -> String {
        let method = if self.reversed {
            "dev.yog.script.host.Array.reverseStream"
        } else {
            "java.util.Arrays.stream"
        };
        format!("{method}({source}, {}, {})", self.start, self.end())
    }
}

fn window_length(length: &str, count: &str, kind: WindowKind) -> String {
    if kind.takes() {
        format!("java.lang.Math.min({length}, java.lang.Math.max(0, {count}))")
    } else {
        format!("java.lang.Math.max(0, {length} - java.lang.Math.max(0, {count}))")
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

/// DoubleStream.min/max use Math.min/max, which propagates any NaN.
fn stream_extremum(code: &str, ty: &Type, name: &str) -> Option<String> {
    let reduce = match (ty, name) {
        (Type::U8 | Type::I32 | Type::I64, _) => format!("{code}.{name}()"),
        (Type::F64, "min") => {
            format!(
                "{code}.reduce(($ysLinqLeft,$ysLinqRight) -> java.lang.Double.compare($ysLinqLeft,$ysLinqRight) <= 0 ? $ysLinqLeft : $ysLinqRight)"
            )
        }
        (Type::F64, "max") => {
            format!(
                "{code}.reduce(($ysLinqLeft,$ysLinqRight) -> java.lang.Double.compare($ysLinqLeft,$ysLinqRight) >= 0 ? $ysLinqLeft : $ysLinqRight)"
            )
        }
        _ => return None,
    };
    Some(format!(
        "{reduce}.orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\"))"
    ))
}

/// Widen to double before averaging, as the bundled generic library does.
/// The bounded i32 fast path is exact, including every intermediate sum.
fn stream_average(code: &str, source: &str, element: &Type, result: &Type) -> Option<String> {
    if result != &Type::F64 {
        return None;
    }
    let widened = match element {
        Type::I32 | Type::I64 => format!("{code}.asDoubleStream()"),
        Type::F64 => code.into(),
        _ => return None,
    };
    let terminal = ".average().orElseThrow(() -> new java.lang.IllegalStateException(\"the sequence has no items\"))";
    let compensated = format!("{widened}{terminal}");
    Some(if element == &Type::I32 {
        format!(
            "(({source}).length <= {EXACT_I32_AVERAGE_INPUT_LIMIT} ? {code}{terminal} : {compensated})"
        )
    } else {
        compensated
    })
}
