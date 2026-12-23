//! Inferred local types for editors. The checker supplies the binding type;
//! no lexical inference is performed by the language client.

use std::collections::BTreeMap;

use crate::{Env, Type, check_source, token::Span};

/// The exact UTF-8 byte position after a written inferred local's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredTypeHint {
    pub span: Span,
    pub ty: String,
}

/// Inferred local binding types from the same project-aware type checker used
/// for the compiler. Unknown or conflicting types and synthetic names are omitted.
#[must_use]
pub fn inferred_type_hints(name: &str, source: &str, env: Env<'_>) -> Vec<InferredTypeHint> {
    let checked = check_source(name, source, env, true);
    collect_types(source, &checked.types)
}

fn collect_types(source: &str, types: &crate::typeck::Types) -> Vec<InferredTypeHint> {
    let mut hints = BTreeMap::<(u32, u32), Option<String>>::new();
    for (span, spelling, ty) in types.inferred_bindings() {
        if !crate::semantic::written_name(source, *span, spelling)
            || !displayable(ty)
            || matches!(ty, Type::Void)
        {
            continue;
        }
        let text = ty.to_string();
        hints
            .entry((span.start, span.end))
            .and_modify(|previous| {
                if previous.as_deref() != Some(text.as_str()) {
                    *previous = None;
                }
            })
            .or_insert(Some(text));
    }
    hints
        .into_iter()
        .filter_map(|((start, end), ty)| {
            Some(InferredTypeHint {
                span: Span { start, end },
                ty: ty?,
            })
        })
        .collect()
}

fn displayable(ty: &Type) -> bool {
    match ty {
        Type::Unknown | Type::Null | Type::Static(..) | Type::Namespace(_) => false,
        Type::Own(_, args) | Type::Tuple(args, _) => args.iter().all(displayable),
        Type::Array(inner, _) | Type::Nullable(inner) => displayable(inner),
        Type::Fn(params, ret) => params.iter().all(displayable) && displayable(ret),
        _ => true,
    }
}

/// A parameter name at the start of its actual argument expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterNameHint {
    pub span: Span,
    pub name: String,
}

/// Both kinds of hints, computed with one project-aware type-check pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlayHints {
    pub types: Vec<InferredTypeHint>,
    pub parameters: Vec<ParameterNameHint>,
}

/// All semantic inlay hints for a source.
#[must_use]
pub fn inlay_hints(name: &str, source: &str, env: Env<'_>) -> InlayHints {
    let checked = check_source(name, source, env, true);
    from_types(source, &checked.types)
}

pub(crate) fn from_types(source: &str, types: &crate::typeck::Types) -> InlayHints {
    let mut parameters = BTreeMap::<u32, Option<(Span, String)>>::new();
    for (span, name) in types.parameter_hints() {
        if source
            .get(span.start as usize..span.end as usize)
            .is_none_or(str::is_empty)
        {
            continue;
        }
        parameters
            .entry(span.start)
            .and_modify(|previous| {
                if previous
                    .as_ref()
                    .is_some_and(|(old_span, old)| old_span != span || old != name)
                {
                    *previous = None;
                }
            })
            .or_insert_with(|| Some((*span, name.clone())));
    }
    InlayHints {
        types: collect_types(source, types),
        parameters: parameters
            .into_values()
            .flatten()
            .map(|(span, name)| ParameterNameHint { span, name })
            .collect(),
    }
}
