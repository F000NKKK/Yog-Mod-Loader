//! Checked native nullable scalar storage. Keep an Option in a lexical
//! local; only checked null operations and narrowed scalar reads consume it.
use yog_script_analyze::{
    PipelineTerminal, Type, Types,
    ast::{self, Expr, ExprKind, TypeKind},
};

use super::{Result, Scope, collection_scalar, decl_type, dictionary, ident, linq};

pub(super) fn binding<'e, 's>(
    value: &'e Expr,
    types: &Types,
    scope: &'s Scope<'_>,
) -> Option<(&'e str, &'s Type)> {
    let ExprKind::Ident(name) = &value.kind else {
        return None;
    };
    if !types.is_local(value) {
        return None;
    }
    scope
        .nullable_scalars
        .get(name)
        .map(|item| (name.as_str(), item))
}

/// A local remembers one checked Option. Explicit type annotations must
/// agree with the exact scalar, and mutable nullable storage remains outside
/// this subset.
pub(super) fn local(
    declared: Option<&ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<Option<(Type, String)>> {
    let Some(Type::Nullable(item)) = types.of(value) else {
        return Ok(None);
    };
    let scalar = collection_scalar::scalar(item)?;
    if mutable {
        return Err("native nullable scalar locals are immutable".into());
    }
    if let Some(declared) = declared {
        let TypeKind::Nullable(written) = &declared.kind else {
            return Err("native nullable scalar local requires the exact nullable type".into());
        };
        if decl_type(written)? != scalar {
            return Err("native nullable scalar local requires the exact nullable type".into());
        }
    }
    Ok(Some((item.as_ref().clone(), lookup(value, types, scope)?)))
}

/// Values outside a null test/coalesce can be read only after the analyzer
/// has narrowed the exact immutable binding to its scalar. No unchecked
/// unwrapping or additional lookup is introduced.
pub(super) fn read(value: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let (name, item) = binding(value, types, scope)?;
    Some((|| {
        if types.of(value) != Some(item) || types.recast(value).is_some() {
            return Err("native nullable scalar read requires checked non-null narrowing".into());
        }
        Ok(format!(
            "({}).expect(\"checked non-null scalar\")",
            ident("v", name)?
        ))
    })())
}

/// Direct terminal expressions or a previously checked immutable Option.
/// The existing LINQ plan proves storage/effect semantics; dictionary
/// lookup retains key evaluation and the exact missing-vs-zero distinction.
pub(super) fn lookup(value: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if types.conversion(value).is_some()
        || types.recast(value).is_some()
        || types.operator(value).is_some()
    {
        return Err("native nullable scalar lookup cannot erase a conversion".into());
    }
    if let Some((name, item)) = binding(value, types, scope) {
        if !matches!(types.of(value), Some(Type::Nullable(inner)) if inner.as_ref() == item) {
            return Err("native nullable scalar lookup requires the exact nullable binding".into());
        }
        return ident("v", name);
    }
    if let Some(plan) = types.primitive_pipeline(value)
        && matches!(
            plan.terminal,
            PipelineTerminal::ElementAtOrDefault(_)
                | PipelineTerminal::FirstOrDefault
                | PipelineTerminal::LastOrDefault
                | PipelineTerminal::SingleOrDefault
        )
    {
        return linq::emit_pipeline(plan, types, scope);
    }
    dictionary::nullable_lookup(value, types, scope)
}
