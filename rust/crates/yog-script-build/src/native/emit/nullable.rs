//! Checked native nullable scalar or value-record storage. Keep an Option in a lexical
//! local; only checked null operations and narrowed value reads consume it.
use yog_script_analyze::{
    Type, Types,
    ast::{self, Expr, ExprKind, TypeKind},
};

use super::{Result, Scope, dictionary, ident, linq, local_scalar};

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
        .nullable_values
        .get(name)
        .map(|item| (name.as_str(), item))
}

/// Nullable results have a lexical copy layout, independent of dictionary
/// storage and the provider wire ABI. A byte Option is not an escaping type.
pub(super) fn value_layout(item: &Type, scope: &Scope<'_>) -> Result<String> {
    if item == &Type::U8 {
        return Ok(local_scalar(item)?.into());
    }
    scope.copy_value_layout(item)
}

/// A local remembers one checked Option. Explicit type annotations must
/// agree with the exact value, and mutable nullable storage remains outside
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
    let layout = value_layout(item, scope)?;
    if mutable {
        return Err("native nullable value locals are immutable".into());
    }
    if let Some(declared) = declared {
        let TypeKind::Nullable(written) = &declared.kind else {
            return Err("native nullable value local requires the exact nullable type".into());
        };
        let written_layout = if item.as_ref() == &Type::U8 {
            scope.decl_type(written)?
        } else {
            scope.copy_value_declaration(written)?
        };
        if written_layout != layout {
            return Err("native nullable value local requires the exact nullable type".into());
        }
    }
    Ok(Some((item.as_ref().clone(), lookup(value, types, scope)?)))
}

/// Values outside a null test/coalesce can be read only after the analyzer
/// has narrowed the exact immutable binding to its value. No unchecked
/// unwrapping or additional lookup is introduced.
pub(super) fn read(value: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let (name, item) = binding(value, types, scope)?;
    Some((|| {
        if types.of(value) != Some(item) || types.recast(value).is_some() {
            return Err("native nullable value read requires checked non-null narrowing".into());
        }
        let kind = if scope.proven_record(item) {
            "record"
        } else {
            "scalar"
        };
        Ok(format!(
            "({}).expect(\"checked non-null {kind}\")",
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
        return Err("native nullable value lookup cannot erase a conversion".into());
    }
    if let Some((name, item)) = binding(value, types, scope) {
        if !matches!(types.of(value), Some(Type::Nullable(inner)) if inner.as_ref() == item) {
            return Err("native nullable value lookup requires the exact nullable binding".into());
        }
        return ident("v", name);
    }
    if let Some(plan) = types.value_window(value)
        && linq::nullable_terminal(&plan.terminal)
    {
        return linq::emit_value_window(plan, types, scope);
    }
    if let Some(plan) = types.primitive_pipeline(value)
        && linq::nullable_terminal(&plan.terminal)
    {
        return linq::emit_pipeline(plan, types, scope);
    }
    if let ExprKind::Call { callee, args } = &value.kind
        && let Some(result) = super::sdk_service::call(value, callee, args, types, scope)
    {
        return result;
    }
    dictionary::nullable_lookup(value, types, scope)
}
