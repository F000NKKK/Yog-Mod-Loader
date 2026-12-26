//! Exact callback-free contiguous sequence proof for authored value records.
//! The native backend must independently prove that the declared element is
//! a generated Copy record; reference classes never gain a native ABI here.
use super::{PipelineTerminal, PrimitiveStage, Type, Types};
use crate::{
    CollectionKind,
    ast::{Arg, Expr, ExprKind},
};

pub struct ValueWindow<'a> {
    pub source: &'a Expr,
    pub element: Type,
    pub stages: Vec<PrimitiveStage<'a>>,
    pub terminal: PipelineTerminal<'a>,
}

impl Types {
    pub fn value_window<'a>(&self, call: &'a Expr) -> Option<ValueWindow<'a>> {
        let (source, name, args) = self.pipeline_call(call)?;
        if !matches!(
            (name, args.len()),
            (
                "Count" | "LongCount" | "Any" | "First" | "Last" | "Single" | "ToArray",
                0
            ) | ("ElementAt" | "Contains", 1)
        ) {
            return None;
        }
        let mut stages = Vec::new();
        let (root, element) = self.value_window_source(source, &mut stages)?;
        if self.method(call)?.type_args.as_slice() != std::slice::from_ref(&element) {
            return None;
        }
        let terminal = if name == "Contains" {
            self.value_contains(args, &element, self.of(call)?)?
        } else {
            let (terminal, extra) = self.pipeline_terminal(name, args, &element, self.of(call)?)?;
            if extra.is_some() {
                return None;
            }
            terminal
        };
        Some(ValueWindow {
            source: root,
            element,
            stages,
            terminal,
        })
    }

    /// The needle is an already evaluated exact local value, never an
    /// effectful call, conversion, custom comparer or reference alias.
    fn value_contains<'a>(
        &self,
        args: &'a [Arg],
        item: &Type,
        result: &Type,
    ) -> Option<PipelineTerminal<'a>> {
        let [arg] = args else { return None };
        let value = &arg.value;
        if result != &Type::Bool
            || arg.name.is_some()
            || arg.pass.is_some()
            || !matches!(value.kind, ExprKind::Ident(_))
            || !self.is_local(value)
            || self.of(value) != Some(item)
            || self.operator(value).is_some()
            || self.conversion(value).is_some()
            || self.recast(value).is_some()
        {
            return None;
        }
        Some(PipelineTerminal::Contains {
            value,
            element: item.clone(),
        })
    }

    fn value_window_source<'a>(
        &self,
        source: &'a Expr,
        stages: &mut Vec<PrimitiveStage<'a>>,
    ) -> Option<(&'a Expr, Type)> {
        if let Some((element, _)) = self.local_sequence_storage(source) {
            return matches!(&element, Type::Own(_, args) if args.is_empty())
                .then_some((source, element));
        }
        let (parent, name, args) = self.pipeline_call(source)?;
        let (root, element) = self.value_window_source(parent, stages)?;
        let (kind, output) = self.collections().checked(self.of(source)?)?;
        if kind != CollectionKind::Enumerable
            || output != &element
            || self.method(source)?.type_args.as_slice() != std::slice::from_ref(&element)
        {
            return None;
        }
        let stage = match (name, args) {
            ("Reverse", []) => PrimitiveStage::Reverse,
            (name, [count]) => self.window_stage(name, count)?,
            _ => return None,
        };
        stages.push(stage);
        Some((root, element))
    }
}
