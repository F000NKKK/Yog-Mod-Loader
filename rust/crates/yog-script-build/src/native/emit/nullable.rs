//! Checked native nullable scalar, value-record and SDK text locals. Keep an
//! Option in lexical storage; narrowed text reads borrow its contents.
use yog_script_analyze::{
    Type, Types,
    ast::{self, BinOp, Expr, ExprKind, TypeKind},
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
    let binding = types.local_binding(value)?;
    let (owner, item) = scope.nullable_values.get(name)?;
    (*owner == binding).then_some((name.as_str(), item))
}

/// Nullable results have a lexical layout, independent of dictionary
/// storage and the provider wire ABI. A byte Option is not an escaping type.
pub(super) fn value_layout(item: &Type, scope: &Scope<'_>) -> Result<String> {
    if let Ok(scalar) = local_scalar(item) {
        return Ok(scalar.into());
    }
    if item == &Type::String {
        return Ok("String".into());
    }
    scope.collection_item(item)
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
    if let Some(code) = crate::native::rust_import::result::optional_local(
        item, declared, value, mutable, types, scope,
    ) {
        return code.map(|code| Some((item.as_ref().clone(), code)));
    }
    if let Some(code) =
        crate::native::verified_import::local(item, declared, value, mutable, types, scope)
    {
        return code.map(|code| Some((item.as_ref().clone(), code)));
    }
    if let Some(code) = super::sdk_record::local(item, declared, value, mutable, types, scope) {
        return code.map(|code| Some((item.as_ref().clone(), code)));
    }
    let layout = value_layout(item, scope)?;
    if mutable {
        return Err("native nullable value locals are immutable".into());
    }
    if let Some(declared) = declared {
        let TypeKind::Nullable(written) = &declared.kind else {
            return Err("native nullable value local requires the exact nullable type".into());
        };
        let written_layout =
            if item.as_ref() == &Type::String && super::text::written_string(written) {
                "String".into()
            } else if local_scalar(item).is_ok() {
                scope.decl_type(written)?
            } else {
                scope.copy_value_declaration(written)?
            };
        if written_layout != layout {
            return Err("native nullable value local requires the exact nullable type".into());
        }
    }
    let mut code = lookup(value, types, scope)?;
    if item.as_ref() == &Type::String && binding(value, types, scope).is_some() {
        // Immutable aliases borrow the existing Option; never move or clone
        // its owned text. Both Option<String> and Option<&str> dereference
        // to the same lexical view.
        code = format!("({code}).as_deref()");
    }
    Ok(Some((item.as_ref().clone(), code)))
}

/// A checked service, import or selected stateless module method owns this
/// nullable text. Never accept arbitrary borrowed text or an unchecked result.
pub(super) fn owned_text(value: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    if !matches!(types.of(value), Some(Type::Nullable(item)) if item.as_ref() == &Type::String) {
        return None;
    }
    let ExprKind::Call { callee, args } = &value.kind else {
        return None;
    };
    if let Some(result) = super::sdk_service::call(value, callee, args, types, scope) {
        return Some(result);
    }
    if let Some(result) = crate::native::rust_import::result::method(value, types, scope) {
        return Some(result);
    }
    let method = types.method(value)?;
    let owner = method.owner.as_deref()?;
    if method.owner_arity != 0 {
        return None;
    }
    let selected = match &callee.kind {
        ExprKind::Ident(name) if !types.is_local(callee) => {
            scope.stateless_mod == Some(owner) && scope.static_methods.contains(name.as_str())
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } => {
            matches!(&expr.kind, ExprKind::Ident(receiver) if receiver == owner)
                && !types.is_local(expr)
                && (scope.stateless_mod == Some(owner)
                    && scope.static_methods.contains(name.text.as_str())
                    || scope.classes.is_some_and(|classes| {
                        classes
                            .stateless_mod_methods
                            .get(owner)
                            .is_some_and(|members| members.contains(name.text.as_str()))
                    }))
        }
        _ => false,
    };
    selected.then(|| super::call(value, callee, args, types, scope))
}

pub(super) fn owned_text_return(value: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if matches!(value.kind, ExprKind::Null) {
        return Ok("None".into());
    }
    if types.conversion(value).is_some() || types.recast(value).is_some() {
        return Err("native nullable text return requires its exact checked type".into());
    }
    if let Some(result) = super::sdk_record::owned_text_return(value, types, scope) {
        return result;
    }
    if matches!(value.kind, ExprKind::Str(_)) && types.of(value) == Some(&Type::String) {
        return super::text::read(value, types, scope)
            .ok_or("native nullable text literal requires a checked string")?
            .map(|code| format!("Some(String::from({code}))"));
    }
    if let Some(owned) = super::text::concatenate(value, types, scope) {
        return owned.map(|value| format!("Some({value})"));
    }
    if let Some(result) = crate::native::rust_import::result::returned_error(value, types, scope) {
        return result;
    }
    if let Some(result) = owned_text(value, types, scope) {
        return result;
    }
    if let Some((name, item)) = binding(value, types, scope)
        && item == &Type::String
        && matches!(types.of(value), Some(Type::Nullable(inner)) if inner.as_ref() == item)
        && types
            .local_binding(value)
            .is_some_and(|id| scope.owned_nullable_text.contains(&id))
    {
        return ident("v", name);
    }
    Err("native nullable text return requires an owned checked result or its owning local".into())
}

/// A synchronous text request borrows stable nullable storage. A checked
/// owned result can instead transfer its string to the request without cloning.
pub(in crate::native) fn request_text(
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if types.conversion(value).is_some() || types.recast(value).is_some() {
        return Err("native nullable text request requires the exact checked type".into());
    }
    if matches!(value.kind, ExprKind::Null) {
        return Ok("None".into());
    }
    if types.of(value) == Some(&Type::String) {
        return super::expression(value, types, scope)
            .map(|code| format!("Some(::std::borrow::Cow::Borrowed({code}))"));
    }
    if !matches!(types.of(value), Some(Type::Nullable(item)) if item.as_ref() == &Type::String) {
        return Err("native nullable text request requires checked text".into());
    }
    if let Some((name, item)) = binding(value, types, scope)
        && item == &Type::String
    {
        let local = ident("v", name)?;
        return Ok(format!(
            "({local}).as_deref().map(::std::borrow::Cow::Borrowed)"
        ));
    }
    if let Some(owned) = owned_text(value, types, scope) {
        return owned.map(|code| format!("({code}).map(::std::borrow::Cow::Owned)"));
    }
    Err("native nullable text request requires stable storage or an owned checked result".into())
}

/// A checked nullable scalar value preserves None and every representation
/// of Some, including zero and floating-point sign bits. No implicit cast,
/// provider wire widening or escape of a borrowed payload is introduced.
pub(in crate::native) fn scalar_value(
    value: &Expr,
    layout: &str,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    exact_copy_value(value, layout, types, scope, |ty| {
        local_scalar(ty).map(str::to_owned)
    })
}

/// Authored local value results use exactly the same Copy layout as
/// collections. Imported wire values still use the restricted scalar codec.
pub(super) fn copy_value(
    value: &Expr,
    layout: &str,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    exact_copy_value(value, layout, types, scope, |ty| scope.collection_item(ty))
}

/// Select the proven storage policy before producing a Rust Option. Keep
/// null lifting and evaluation identical for every accepted Copy layout.
fn exact_copy_value(
    value: &Expr,
    layout: &str,
    types: &Types,
    scope: &Scope<'_>,
    storage: impl Fn(&Type) -> Result<String>,
) -> Result<String> {
    if types.conversion(value).is_some() || types.recast(value).is_some() {
        return Err("native nullable copy requires an exact checked value".into());
    }
    if matches!(value.kind, ExprKind::Null) {
        return Ok("None".into());
    }
    match types.of(value) {
        Some(Type::Nullable(item)) if storage(item)? == layout => lookup(value, types, scope),
        Some(item) if storage(item)? == layout => {
            super::expression(value, types, scope).map(|code| format!("Some({code})"))
        }
        _ => Err("native nullable copy requires an exact checked value".into()),
    }
}

fn authored_owner(owner: &str, scope: &Scope<'_>) -> bool {
    scope.stateless_mod == Some(owner)
        || scope.owner == Some(owner)
        || scope.struct_fields.contains_key(owner)
        || scope.classes.is_some_and(|classes| {
            classes.stateless_mod_methods.contains_key(owner)
                || classes.static_methods.contains_key(owner)
                || classes.sealed.contains(owner)
        })
}

fn matches_value_argument(
    arg: &ast::Arg,
    expected: &Type,
    types: &Types,
    scope: &Scope<'_>,
) -> bool {
    let Type::Nullable(item) = expected else {
        return false;
    };
    arg.pass.is_none()
        && (item.as_ref() == &Type::String || scope.collection_item(item).is_ok())
        && types.conversion(&arg.value).is_none()
        && types.recast(&arg.value).is_none()
        && (types.of(&arg.value) == Some(expected)
            || types.of(&arg.value) == Some(item)
            || matches!(arg.value.kind, ExprKind::Null))
}

pub(super) fn authored_argument_matches(
    arg: &ast::Arg,
    index: usize,
    method: &yog_script_analyze::MethodUse,
    types: &Types,
    scope: &Scope<'_>,
) -> bool {
    method.owner_arity == 0
        && method.overload == 0
        && method.parameter_passes.get(index) == Some(&None)
        && method
            .owner
            .as_deref()
            .is_some_and(|owner| authored_owner(owner, scope))
        && !super::super::rust_import::is_call(method, scope)
        && method
            .taken
            .get(index)
            .is_some_and(|expected| matches_value_argument(arg, expected, types, scope))
}

pub(super) fn authored_argument(
    arg: &ast::Arg,
    index: usize,
    method: &yog_script_analyze::MethodUse,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    if !authored_argument_matches(arg, index, method, types, scope) {
        return None;
    }
    let Type::Nullable(item) = method.taken.get(index)? else {
        return None;
    };
    if item.as_ref() == &Type::String {
        return Some((|| {
            if matches!(arg.value.kind, ExprKind::Null) {
                return Ok("None".into());
            }
            if types.of(&arg.value) == Some(&Type::String) {
                return super::expression(&arg.value, types, scope)
                    .map(|value| format!("Some({value})"));
            }
            lookup(&arg.value, types, scope).map(|value| format!("({value}).as_deref()"))
        })());
    }
    Some(
        scope
            .collection_item(item)
            .and_then(|layout| copy_value(&arg.value, &layout, types, scope)),
    )
}

/// A resolved authored optional value call uses ordinary method lowering.
fn authored_copy_call(value: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    if !matches!(types.of(value), Some(Type::Nullable(item)) if scope.collection_item(item).is_ok())
    {
        return None;
    }
    let ExprKind::Call { callee, args } = &value.kind else {
        return None;
    };
    let method = types.method(value)?;
    let owner = method.owner.as_deref()?;
    authored_owner(owner, scope).then(|| super::call(value, callee, args, types, scope))
}

/// Nullable fields and bindings preserve their checked Option carrier.
/// A scalar projection requires checked non-null narrowing; no unchecked
/// unwrapping or extra lookup is introduced.
pub(super) fn read(value: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    if let Some((field, layout)) = scalar_field(value, types, scope) {
        return Some((|| {
            if types.recast(value).is_some() {
                return Err("native nullable field read cannot erase a conversion".into());
            }
            let field = format!("self.{}", ident("f", field)?);
            match types.of(value) {
                Some(Type::Nullable(item)) if local_scalar(item).ok() == Some(layout) => Ok(field),
                Some(item) if local_scalar(item).ok() == Some(layout) => Ok(format!(
                    "({field}).expect(\"checked non-null scalar field\")"
                )),
                _ => Err("native nullable field read requires checked exact type".into()),
            }
        })());
    }
    let (name, item) = binding(value, types, scope)?;
    Some((|| {
        if scope.owned_object(value, types) {
            return Err("native nullable object can only be read through a checked loan".into());
        }
        if types.of(value) != Some(item) || types.recast(value).is_some() {
            return Err("native nullable value read requires checked non-null narrowing".into());
        }
        if matches!(item, Type::Own(name,args) if args.is_empty() && crate::native::verified_import::record(name,scope).is_some())
            || crate::native::verified_import::root_compound(item, scope).is_some()
        {
            return Err(
                "verified Rust record values cannot escape their lexical projections".into(),
            );
        }
        if super::sdk_record::shape(item).is_some() {
            return Err("native SDK record values cannot escape their lexical projections".into());
        }
        if item == &Type::String {
            return Ok(format!(
                "({}).as_deref().expect(\"checked non-null text\")",
                ident("v", name)?
            ));
        }
        let kind = if scope.record_name(item).is_some() {
            "record"
        } else if scope.struct_name(item).is_some() {
            "struct"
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
    // A selected Copy value has one exact Option carrier. Branches keep
    // their evaluation order and null lifting; no allocation or clone.
    if let Some(Type::Nullable(item)) = types.of(value)
        && let Ok(layout) = scope.collection_item(item)
    {
        match &value.kind {
            ExprKind::Conditional {
                cond,
                then,
                otherwise,
            } if types.of(cond) == Some(&Type::Bool) => {
                let condition = super::expression(cond, types, scope)?;
                let yes = copy_value(then, &layout, types, scope)?;
                let no = copy_value(otherwise, &layout, types, scope)?;
                return Ok(format!("(if {condition} {{ {yes} }} else {{ {no} }})"));
            }
            ExprKind::Binary {
                op: BinOp::Coalesce,
                left,
                right,
            } if types.of(left) == types.of(value) || matches!(left.kind, ExprKind::Null) => {
                let fallback = copy_value(right, &layout, types, scope)?;
                if matches!(left.kind, ExprKind::Null) {
                    return Ok(fallback);
                }
                let selected = lookup(left, types, scope)?;
                return Ok(format!(
                    "(match {selected} {{ Some(value) => Some(value), None => {fallback} }})"
                ));
            }
            _ => {}
        }
    }
    if let ExprKind::Call { callee, args } = &value.kind
        && matches!(types.of(value), Some(Type::Nullable(_)))
        && let Some(result) =
            crate::native::verified_import::factory_call(value, callee, args, types, scope)
    {
        return result;
    }
    if let Some((field, layout)) = scalar_field(value, types, scope) {
        if !matches!(types.of(value), Some(Type::Nullable(item)) if local_scalar(item).ok() == Some(layout))
        {
            return Err("native nullable field lookup requires its exact nullable type".into());
        }
        return Ok(format!("self.{}", ident("f", field)?));
    }
    if let Some(result) = super::slots::lookup(value, types, scope) {
        return result;
    }
    if let Some((name, item)) = binding(value, types, scope) {
        if !matches!(types.of(value), Some(Type::Nullable(inner)) if inner.as_ref() == item) {
            return Err("native nullable value lookup requires the exact nullable binding".into());
        }
        return ident("v", name);
    }
    if let Some(result) = crate::native::verified_import::read(value, types, scope) {
        return result;
    }
    if crate::native::rust_import::result::direct_optional(value, types, scope) {
        return super::call_result_import(value, types, scope);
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
    if let Some(result) = crate::native::rust_import::result::method(value, types, scope) {
        return result;
    }
    if let Some(result) = owned_text(value, types, scope) {
        return result;
    }
    if let Some(result) = authored_copy_call(value, types, scope) {
        return result;
    }
    if let ExprKind::Call { callee, args } = &value.kind
        && let Some(result) = super::sdk_service::call(value, callee, args, types, scope)
    {
        return result;
    }
    if let ExprKind::Call { callee, args } = &value.kind
        && let Some(result) = super::sdk_data::call(value, callee, args, types, scope)
    {
        return result;
    }
    dictionary::nullable_lookup(value, types, scope)
}

/// A field stores an owned Copy scalar Option. Only a checked direct
/// receiver projection can read or replace it; no reference to the payload
/// is produced. Resolve declared field storage even after narrowing.
fn scalar_field<'e, 's>(
    value: &'e Expr,
    types: &Types,
    scope: &'s Scope<'_>,
) -> Option<(&'e str, &'s str)> {
    let field = scope.instance_field(value, types)?;
    Some((field, scope.optional_scalar_fields.get(field)?.as_str()))
}

pub(super) fn assign_field(
    place: &Expr,
    op: Option<&BinOp>,
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let (field, layout) = scalar_field(place, types, scope)?;
    Some((|| {
        if op.is_some()
            || types.assigned(place).is_some()
            || scope.readonly_receiver
            || scope.readonly_fields.contains(field)
        {
            return Err("native nullable scalar field requires mutable exact assignment".into());
        }
        let code = scalar_value(value, layout, types, scope)?;
        Ok(format!("self.{} = {code};\n", ident("f", field)?))
    })())
}
