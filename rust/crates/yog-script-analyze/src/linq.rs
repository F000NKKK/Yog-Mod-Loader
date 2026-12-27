//! Backend-independent, checked plans for collection terminals. No renderer
//! may recognize a method merely because an authored type shares its name.
mod value_window;
pub use value_window::{ValueSequence, ValueSequenceEqual, ValueWindow};

use crate::{
    CollectionKind, Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};

/// The exact primitive storage and checked operation used by native and JVM lowering.
pub struct PrimitiveLinq<'a> {
    pub source: &'a Expr,
    pub element: Type,
    pub storage: SequenceStorage,
    pub operation: PrimitiveLinqOperation<'a>,
}

/// The checked storage contract; backends decide which forms are contiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceStorage {
    Array,
    Collection(CollectionKind),
}

/// Operations that need no user callbacks and can avoid enumerator allocation.
pub enum PrimitiveLinqOperation<'a> {
    Count,
    LongCount,
    Any,
    ToArray,
    SequenceEqual(&'a Expr, SequenceStorage),
}

impl Types {
    /// A proven terminal on local flat primitive storage. Do not remove
    /// user conversions, callbacks, nullable receivers or evaluation effects.
    pub fn primitive_linq<'a>(
        &self,
        call: &Expr,
        callee: &'a Expr,
        args: &'a [Arg],
    ) -> Option<PrimitiveLinq<'a>> {
        let ExprKind::Member {
            expr: source,
            name,
            safe: false,
        } = &callee.kind
        else {
            return None;
        };
        let used = self.method(call)?;
        if !used.extension
            || !used.library_linq_extension
            || used.owner.as_deref() != Some("Enumerable")
            || used.owner_arity != 0
            || used.rest_from.is_some()
        {
            return None;
        }
        let (element, storage) = self.primitive_storage(source)?;
        if used.type_args.as_slice() != std::slice::from_ref(&element) {
            return None;
        }
        let operation = match (name.text.as_str(), args, &used.ret) {
            ("Count", [], Type::I32) => PrimitiveLinqOperation::Count,
            ("LongCount", [], Type::I64) => PrimitiveLinqOperation::LongCount,
            ("Any", [], Type::Bool) => PrimitiveLinqOperation::Any,
            ("ToArray", [], Type::Array(_, 1))
                if self.of(call) == Some(&Type::Array(Box::new(element.clone()), 1)) =>
            {
                PrimitiveLinqOperation::ToArray
            }
            ("SequenceEqual", [other], Type::Bool)
                if other.name.is_none() && matches!(other.pass, None | Some(Pass::In)) =>
            {
                let (other_element, other_storage) = self.primitive_storage(&other.value)?;
                if element != other_element {
                    return None;
                }
                PrimitiveLinqOperation::SequenceEqual(&other.value, other_storage)
            }
            _ => return None,
        };
        Some(PrimitiveLinq {
            source,
            element,
            storage,
            operation,
        })
    }

    fn primitive_storage(&self, value: &Expr) -> Option<(Type, SequenceStorage)> {
        let (item, storage) = self.local_sequence_storage(value)?;
        match item {
            Type::I8
            | Type::I16
            | Type::I32
            | Type::I64
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Bool
            | Type::Char
            | Type::F32
            | Type::F64 => Some((item, storage)),
            _ => None,
        }
    }

    fn local_sequence_storage(&self, value: &Expr) -> Option<(Type, SequenceStorage)> {
        if !matches!(value.kind, ExprKind::Ident(_))
            || !self.is_local(value)
            || self.operator(value).is_some()
            || self.recast(value).is_some()
        {
            return None;
        }
        if let Some(conversion) = self.conversion(value)
            && (conversion.owner != Type::own(yog_script_ids::system::ARRAY)
                || conversion.method != yog_script_ids::system::ARRAY_VIEW)
        {
            return None;
        }
        let ty = self.of(value)?;
        let (item, storage) = match ty {
            Type::Array(item, 1) => (item.as_ref(), SequenceStorage::Array),
            _ => {
                let (kind, item) = self.collections().checked(ty)?;
                (item, SequenceStorage::Collection(kind))
            }
        };
        Some((item.clone(), storage))
    }
}

/// Up to this many i32 values, every signed partial sum is at most 2^53
/// in magnitude. Widening each item to binary64 and compensated addition
/// is therefore identical to exact i64 accumulation followed by division.
pub const EXACT_I32_AVERAGE_INPUT_LIMIT: usize = 1 << (53 - 31);

/// Immediate consumption of a checked lazy primitive sequence. A plan never
/// represents an escaping enumerable or a dynamic callback.
pub struct PrimitivePipeline<'a> {
    pub source: &'a Expr,
    pub stages: Vec<PrimitiveStage<'a>>,
    pub terminal: PipelineTerminal<'a>,
}

pub enum PrimitiveStage<'a> {
    Filter(PrimitiveCallback<'a>),
    Map(PrimitiveCallback<'a>),
    Take(&'a Expr),
    Skip(&'a Expr),
    TakeLast(&'a Expr),
    SkipLast(&'a Expr),
    Reverse,
    TakeWhile(PrimitiveCallback<'a>),
    SkipWhile(PrimitiveCallback<'a>),
}

/// A bounded window in its logical sequence order. Both backends map it
/// to the same physical end of contiguous storage.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    TakeFront,
    SkipFront,
    TakeBack,
    SkipBack,
}

impl WindowKind {
    pub fn physical(self, reversed: bool) -> Self {
        if !reversed {
            return self;
        }
        match self {
            Self::TakeFront => Self::TakeBack,
            Self::SkipFront => Self::SkipBack,
            Self::TakeBack => Self::TakeFront,
            Self::SkipBack => Self::SkipFront,
        }
    }

    pub fn takes(self) -> bool {
        matches!(self, Self::TakeFront | Self::TakeBack)
    }
}

impl<'a> PrimitiveStage<'a> {
    pub fn window(&self) -> Option<(WindowKind, &'a Expr)> {
        Some(match self {
            Self::Take(count) => (WindowKind::TakeFront, count),
            Self::Skip(count) => (WindowKind::SkipFront, count),
            Self::TakeLast(count) => (WindowKind::TakeBack, count),
            Self::SkipLast(count) => (WindowKind::SkipBack, count),
            _ => return None,
        })
    }

    pub fn contiguous(&self) -> bool {
        self.window().is_some() || matches!(self, Self::Reverse)
    }
}

pub struct PrimitiveCallback<'a> {
    pub lambda: &'a Expr,
    pub parameter: &'a str,
    pub input: Type,
    pub body: &'a Expr,
}

pub enum PipelineTerminal<'a> {
    Count,
    LongCount,
    Any,
    All(PrimitiveCallback<'a>),
    Contains { value: &'a Expr, element: Type },
    First,
    Last,
    Single,
    FirstOrDefault,
    LastOrDefault,
    SingleOrDefault,
    ElementAt(&'a Expr),
    ElementAtOrDefault(&'a Expr),
    Sum(Type),
    Min(Type),
    Max(Type),
    Average { element: Type, result: Type },
    ToArray,
}

impl Types {
    /// Recognize only exact bundled LINQ calls on contiguous native
    /// primitive storage. Projections may be skipped by a count on the JVM;
    /// requiring callbacks to be total and effect-free makes that observable
    /// behavior identical to the native single traversal.
    pub fn primitive_pipeline<'a>(&self, call: &'a Expr) -> Option<PrimitivePipeline<'a>> {
        let (source, name, args) = self.pipeline_call(call)?;
        let mut stages = Vec::new();
        let (root, item) = self.pipeline_source(source, &mut stages)?;
        let used = self.method(call)?;
        let result = self.of(call)?;
        // Numeric Sum/Average overloads without a selector are
        // non-generic; Min/Max selectors additionally infer the result.
        let exact_arguments = match (name, args) {
            ("Sum" | "Average", []) => used.type_args.is_empty(),
            ("Min" | "Max", [_]) => used.type_args.as_slice() == [item.clone(), result.clone()],
            _ => used.type_args.as_slice() == std::slice::from_ref(&item),
        };
        if !exact_arguments {
            return None;
        }
        let (terminal, final_stage) = self.pipeline_terminal(name, args, &item, result)?;
        stages.extend(final_stage);
        // Flat bytes have proven storage but no general native scalar
        // callback contract. Only contiguous positional, cardinality,
        // copy, membership, optional positional terminals and exact extrema
        // may use it.
        if item == Type::U8
            && (!stages.iter().all(PrimitiveStage::contiguous)
                || !matches!(
                    terminal,
                    PipelineTerminal::Count
                        | PipelineTerminal::LongCount
                        | PipelineTerminal::Any
                        | PipelineTerminal::ToArray
                        | PipelineTerminal::Contains { .. }
                        | PipelineTerminal::First
                        | PipelineTerminal::Last
                        | PipelineTerminal::Single
                        | PipelineTerminal::ElementAt(_)
                        | PipelineTerminal::FirstOrDefault
                        | PipelineTerminal::LastOrDefault
                        | PipelineTerminal::SingleOrDefault
                        | PipelineTerminal::ElementAtOrDefault(_)
                        | PipelineTerminal::Min(Type::U8)
                        | PipelineTerminal::Max(Type::U8)
                ))
        {
            return None;
        }
        if stages.is_empty()
            && !matches!(
                terminal,
                PipelineTerminal::All(_)
                    | PipelineTerminal::Contains { .. }
                    | PipelineTerminal::First
                    | PipelineTerminal::Last
                    | PipelineTerminal::Single
                    | PipelineTerminal::FirstOrDefault
                    | PipelineTerminal::LastOrDefault
                    | PipelineTerminal::SingleOrDefault
                    | PipelineTerminal::ElementAt(_)
                    | PipelineTerminal::ElementAtOrDefault(_)
                    | PipelineTerminal::Sum(_)
                    | PipelineTerminal::Min(_)
                    | PipelineTerminal::Max(_)
                    | PipelineTerminal::Average { .. }
            )
        {
            return None;
        }
        Some(PrimitivePipeline {
            source: root,
            stages,
            terminal,
        })
    }

    /// The terminal and its optional final map/filter. All keeps its
    /// predicate separate: filtering would make a failed predicate invisible.
    fn pipeline_terminal<'a>(
        &self,
        name: &str,
        args: &'a [Arg],
        item: &Type,
        result: &Type,
    ) -> Option<(PipelineTerminal<'a>, Option<PrimitiveStage<'a>>)> {
        if name == "Sum" {
            if !matches!(result, Type::I32 | Type::I64 | Type::F32 | Type::F64) {
                return None;
            }
            let selector = match args {
                [] if item == result => None,
                [selector] => Some(PrimitiveStage::Map(
                    self.primitive_callback(selector, item, result)?,
                )),
                _ => return None,
            };
            return Some((PipelineTerminal::Sum(result.clone()), selector));
        }
        if matches!(name, "Min" | "Max") {
            let exact_byte = args.is_empty() && item == &Type::U8 && result == item;
            if !pipeline_scalar(result) && !exact_byte {
                return None;
            }
            let selector = match args {
                [] if item == result => None,
                [selector] => Some(PrimitiveStage::Map(
                    self.primitive_callback(selector, item, result)?,
                )),
                _ => return None,
            };
            let terminal = if name == "Min" {
                PipelineTerminal::Min(result.clone())
            } else {
                PipelineTerminal::Max(result.clone())
            };
            return Some((terminal, selector));
        }
        if name == "Average" {
            let element = match args {
                [] => item.clone(),
                [selector] => {
                    let Type::Fn(_, output) = self.of(&selector.value)? else {
                        return None;
                    };
                    output.as_ref().clone()
                }
                _ => return None,
            };
            let expected = match element {
                Type::I32 | Type::I64 | Type::F64 => Type::F64,
                Type::F32 => Type::F32,
                _ => return None,
            };
            if result != &expected {
                return None;
            }
            let selector = match args {
                [] => None,
                [selector] => Some(PrimitiveStage::Map(
                    self.primitive_callback(selector, item, &element)?,
                )),
                _ => return None,
            };
            return Some((
                PipelineTerminal::Average {
                    element,
                    result: expected,
                },
                selector,
            ));
        }
        if name == "Contains" && result == &Type::Bool {
            let [value] = args else { return None };
            if value.name.is_some()
                || value.pass.is_some()
                || self.of(&value.value) != Some(item)
                || !self.total_membership_expression(&value.value)
            {
                return None;
            }
            return Some((
                PipelineTerminal::Contains {
                    value: &value.value,
                    element: item.clone(),
                },
                None,
            ));
        }
        let indexed = name == "ElementAt" && result == item;
        let nullable_indexed = name == "ElementAtOrDefault"
            && matches!(result, Type::Nullable(inner) if inner.as_ref() == item);
        if indexed || nullable_indexed {
            let [index] = args else { return None };
            if index.name.is_some()
                || index.pass.is_some()
                || self.of(&index.value) != Some(&Type::I32)
                || !self.total_scalar_expression(&index.value)
            {
                return None;
            }
            let terminal = if nullable_indexed {
                PipelineTerminal::ElementAtOrDefault(&index.value)
            } else {
                PipelineTerminal::ElementAt(&index.value)
            };
            return Some((terminal, None));
        }
        let terminal = match (name, result) {
            ("Count", Type::I32) => PipelineTerminal::Count,
            ("LongCount", Type::I64) => PipelineTerminal::LongCount,
            ("Any", Type::Bool) => PipelineTerminal::Any,
            ("All", Type::Bool) => {
                let [predicate] = args else { return None };
                return Some((
                    PipelineTerminal::All(self.primitive_callback(predicate, item, &Type::Bool)?),
                    None,
                ));
            }
            ("First", ty) if ty == item => PipelineTerminal::First,
            ("Last", ty) if ty == item => PipelineTerminal::Last,
            ("Single", ty) if ty == item => PipelineTerminal::Single,
            ("FirstOrDefault", Type::Nullable(inner)) if inner.as_ref() == item => {
                PipelineTerminal::FirstOrDefault
            }
            ("LastOrDefault", Type::Nullable(inner)) if inner.as_ref() == item => {
                PipelineTerminal::LastOrDefault
            }
            ("SingleOrDefault", Type::Nullable(inner)) if inner.as_ref() == item => {
                PipelineTerminal::SingleOrDefault
            }
            ("ToArray", Type::Array(element, 1)) if element.as_ref() == item => {
                PipelineTerminal::ToArray
            }
            _ => return None,
        };
        let filter = match args {
            [] => None,
            [predicate]
                if matches!(
                    terminal,
                    PipelineTerminal::Count
                        | PipelineTerminal::Any
                        | PipelineTerminal::First
                        | PipelineTerminal::Last
                        | PipelineTerminal::Single
                        | PipelineTerminal::FirstOrDefault
                        | PipelineTerminal::LastOrDefault
                        | PipelineTerminal::SingleOrDefault
                ) =>
            {
                Some(PrimitiveStage::Filter(self.primitive_callback(
                    predicate,
                    item,
                    &Type::Bool,
                )?))
            }
            _ => return None,
        };
        Some((terminal, filter))
    }

    fn pipeline_call<'a>(&self, call: &'a Expr) -> Option<(&'a Expr, &'a str, &'a [Arg])> {
        if self.operator(call).is_some()
            || self.conversion(call).is_some()
            || self.recast(call).is_some()
        {
            return None;
        }
        let ExprKind::Call { callee, args } = &call.kind else {
            return None;
        };
        let ExprKind::Member {
            expr: source,
            name,
            safe: false,
        } = &callee.kind
        else {
            return None;
        };
        let used = self.method(call)?;
        (used.extension
            && used.library_linq_extension
            && used.owner.as_deref() == Some("Enumerable")
            && used.owner_arity == 0
            && used.rest_from.is_none())
        .then_some((source, name.text.as_str(), args))
    }

    fn pipeline_source<'a>(
        &self,
        source: &'a Expr,
        stages: &mut Vec<PrimitiveStage<'a>>,
    ) -> Option<(&'a Expr, Type)> {
        if let Some((element, storage)) = self.primitive_storage(source) {
            let flat_byte = element == Type::U8
                && matches!(
                    storage,
                    SequenceStorage::Array | SequenceStorage::Collection(CollectionKind::List)
                );
            return (pipeline_scalar(&element) || flat_byte).then_some((source, element));
        }
        let (parent, name, args) = self.pipeline_call(source)?;
        let (root, input) = self.pipeline_source(parent, stages)?;
        let (kind, output) = self.collections().checked(self.of(source)?)?;
        if kind != CollectionKind::Enumerable || (!pipeline_scalar(output) && output != &Type::U8) {
            return None;
        }
        if (input == Type::U8 || output == &Type::U8)
            && !matches!(name, "Take" | "Skip" | "TakeLast" | "SkipLast" | "Reverse")
        {
            return None;
        }
        let used = self.method(source)?;
        let same_item =
            output == &input && used.type_args.as_slice() == std::slice::from_ref(&input);
        let contiguous = stages.iter().all(PrimitiveStage::contiguous);
        if name == "Reverse" {
            if !args.is_empty() || !same_item || !contiguous {
                return None;
            }
            stages.push(PrimitiveStage::Reverse);
            return Some((root, output.clone()));
        }
        let [callback] = args else { return None };
        let stage = match name {
            "Where" if same_item => {
                PrimitiveStage::Filter(self.primitive_callback(callback, &input, &Type::Bool)?)
            }
            "Select" if used.type_args.as_slice() == [input.clone(), output.clone()] => {
                PrimitiveStage::Map(self.primitive_callback(callback, &input, output)?)
            }
            "Take" | "Skip" | "TakeLast" | "SkipLast"
                if same_item && (matches!(name, "Take" | "Skip") || contiguous) =>
            {
                self.window_stage(name, callback)?
            }
            "TakeWhile" if same_item => {
                PrimitiveStage::TakeWhile(self.primitive_callback(callback, &input, &Type::Bool)?)
            }
            "SkipWhile" if same_item => {
                PrimitiveStage::SkipWhile(self.primitive_callback(callback, &input, &Type::Bool)?)
            }
            _ => return None,
        };
        stages.push(stage);
        Some((root, output.clone()))
    }

    fn window_stage<'a>(&self, name: &str, count: &'a Arg) -> Option<PrimitiveStage<'a>> {
        if count.name.is_some()
            || count.pass.is_some()
            || self.of(&count.value) != Some(&Type::I32)
            || !self.total_scalar_expression(&count.value)
        {
            return None;
        }
        let count = &count.value;
        Some(match name {
            "Take" => PrimitiveStage::Take(count),
            "Skip" => PrimitiveStage::Skip(count),
            "TakeLast" => PrimitiveStage::TakeLast(count),
            "SkipLast" => PrimitiveStage::SkipLast(count),
            _ => return None,
        })
    }

    fn primitive_callback<'a>(
        &self,
        argument: &'a Arg,
        input: &Type,
        output: &Type,
    ) -> Option<PrimitiveCallback<'a>> {
        use crate::ast::LambdaBody;
        if argument.name.is_some() || argument.pass.is_some() {
            return None;
        }
        let ExprKind::Lambda {
            params,
            body: LambdaBody::Expr(body),
            asynchronous: false,
        } = &argument.value.kind
        else {
            return None;
        };
        let [parameter] = params.as_slice() else {
            return None;
        };
        if self.of(&argument.value)
            != Some(&Type::Fn(vec![input.clone()], Box::new(output.clone())))
            || self.of(body) != Some(output)
            || !self.total_scalar_expression(body)
        {
            return None;
        }
        Some(PrimitiveCallback {
            lambda: &argument.value,
            parameter: parameter.name.text.as_str(),
            input: input.clone(),
            body,
        })
    }

    /// Membership needs a total needle expression. Unlike callback
    /// arithmetic, an exact byte local or literal is already supported
    /// by both renderers without any widening or conversion.
    fn total_membership_expression(&self, value: &Expr) -> bool {
        if self.of(value) != Some(&Type::U8) {
            return self.total_scalar_expression(value);
        }
        if self.operator(value).is_some()
            || self.conversion(value).is_some()
            || self.recast(value).is_some()
        {
            return false;
        }
        match &value.kind {
            ExprKind::Ident(_) => self.is_local(value),
            ExprKind::Int(number) => u8::try_from(*number).is_ok(),
            ExprKind::Unit { value, unit } if unit == "u8" => value.parse::<u8>().is_ok(),
            _ => false,
        }
    }

    /// No indexing, calls, field/property reads, checked arithmetic or
    /// mutation. Scalar locals may be captured because the entire query is
    /// consumed immediately and none of its callbacks can change them.
    fn total_scalar_expression(&self, value: &Expr) -> bool {
        use crate::ast::{BinOp, UnOp};
        if !self.of(value).is_some_and(pipeline_scalar)
            || self.operator(value).is_some()
            || self.conversion(value).is_some()
            || self.recast(value).is_some()
        {
            return false;
        }
        match &value.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) => true,
            ExprKind::Unit { unit, .. } => unit == "f32",
            ExprKind::Ident(_) => self.is_local(value),
            ExprKind::Unary {
                op: UnOp::Neg | UnOp::Not,
                expr,
            } => self.total_scalar_expression(expr),
            ExprKind::Binary { op, left, right } => {
                let allowed = match op {
                    BinOp::Eq
                    | BinOp::NotEq
                    | BinOp::Lt
                    | BinOp::LtEq
                    | BinOp::Gt
                    | BinOp::GtEq
                    | BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::And
                    | BinOp::Or => true,
                    BinOp::Div | BinOp::Rem => {
                        matches!(self.of(left), Some(Type::F32 | Type::F64))
                            || matches!(right.kind, ExprKind::Int(n) if n != 0)
                    }
                    _ => false,
                };
                let exact_or_promoted = match (self.of(left), self.of(right), self.of(value)) {
                    (Some(a), Some(b), Some(result)) => {
                        a == b || Type::signed_binary_promotion(*op, (a, b), result)
                    }
                    _ => false,
                };
                allowed
                    && exact_or_promoted
                    && self.total_scalar_expression(left)
                    && self.total_scalar_expression(right)
            }
            ExprKind::Conditional {
                cond,
                then,
                otherwise,
            } => {
                self.total_scalar_expression(cond)
                    && self.total_scalar_expression(then)
                    && self.total_scalar_expression(otherwise)
            }
            _ => false,
        }
    }
}

fn pipeline_scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool
    )
}
