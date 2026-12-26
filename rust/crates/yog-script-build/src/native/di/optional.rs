//! Native optional DI uses the existing host graph and an inline Option<Arc>.
//! The checker narrows the immutable local; a borrowed handle does not clone.
use std::collections::BTreeMap;
use yog_script_analyze::{
    Type, Types,
    ast::{BinOp, Binding, Expr, ExprKind, Method, MethodBody, Stmt, TypeKind},
};
use yog_script_ids::system::SHARED;

use super::{Resolution, ResolutionKind, Result, authored_name, emit, named_type, shared_item};

pub(super) fn written_item(
    ty: &yog_script_analyze::ast::Type,
) -> Option<&yog_script_analyze::ast::Type> {
    let TypeKind::Nullable(inner) = &ty.kind else {
        return None;
    };
    shared_item(inner)
}

pub(super) fn service(ty: &Type) -> Option<&Type> {
    let Type::Nullable(inner) = ty else {
        return None;
    };
    let Type::Own(owner, items) = inner.as_ref() else {
        return None;
    };
    match items.as_slice() {
        [service] if owner == SHARED => Some(service),
        _ => None,
    }
}

/// Until native optional bindings have declaration identities in the
/// emitter, reject ambiguous shadowing rather than accidentally unwrapping
/// a different local. Ordinary nonoptional scopes remain unchanged.
pub(super) fn bind_locals(
    method: &Method,
    types: &Types,
    scope: &mut emit::Scope<'_>,
) -> Result<()> {
    let Some(MethodBody::Block(block)) = method.body.as_ref() else {
        return Ok(());
    };
    let mut names = BTreeMap::<&str, usize>::new();
    for p in &method.params {
        *names.entry(&p.name.text).or_default() += 1;
    }
    let mut pending = block.stmts.iter().collect::<Vec<_>>();
    while let Some(stmt) = pending.pop() {
        let binding = match stmt {
            Stmt::Local { binding, .. } | Stmt::Foreach { binding, .. } => Some(binding),
            _ => None,
        };
        if let Some(binding) = binding {
            for name in binding.names() {
                *names.entry(name).or_default() += 1;
            }
            if let Binding::One(name) = binding
                && matches!(stmt, Stmt::Local { value: Some(value), .. }
                    if types.of(value).and_then(service).is_some())
            {
                scope.host_di_optional_locals.insert(name.text.clone());
            }
        }
        pending.extend(stmt.inner());
    }
    if scope
        .host_di_optional_locals
        .iter()
        .any(|name| names.get(name.as_str()) != Some(&1))
    {
        return Err("native optional Shared locals cannot shadow another binding".into());
    }
    Ok(())
}

pub(super) fn local(
    statement: &Stmt,
    types: &Types,
    scope: &emit::Scope<'_>,
    parameter: &str,
) -> Result<Option<String>> {
    let Stmt::Local {
        ty: declared,
        binding: Binding::One(name),
        value: Some(value),
        mutable,
    } = statement
    else {
        return Ok(None);
    };
    let Some(item) = types.of(value).and_then(service) else {
        return Ok(None);
    };
    if *mutable
        || !scope.host_di_optional_locals.contains(&name.text)
        || declared.as_ref().is_some_and(|ty| {
            !written_item(ty)
                .is_some_and(|ty| authored_name(item).is_ok_and(|name| named_type(ty, name)))
        })
    {
        return Err("native DI requires an immutable exact optional Shared local".into());
    }
    let resolution = Resolution::checked_kind(value, types, parameter, ResolutionKind::Optional)?;
    Ok(Some(format!(
        "let {} = {};\n",
        emit::ident("v", &name.text)?,
        resolution.render_kind(parameter, scope, ResolutionKind::Optional)?
    )))
}

/// Null tests on a checked optional local borrow the Option; a direct test
/// performs one activating lookup, not a metadata-only registration probe.
pub(super) fn null_test(
    value: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Binary { op, left, right } = &value.kind else {
        return None;
    };
    if !matches!(op, BinOp::Eq | BinOp::NotEq) {
        return None;
    }
    let nullable = match (types.of(left)?, types.of(right)?) {
        (a, Type::Null) if service(a).is_some() => left,
        (Type::Null, b) if service(b).is_some() => right,
        _ => return None,
    };
    Some((|| {
        let handle = if let ExprKind::Ident(name) = &nullable.kind
            && types.is_local(nullable)
            && scope.host_di_optional_locals.contains(name)
        {
            emit::ident("v", name)?
        } else {
            let parameter = scope
                .host_di_scope
                .ok_or("native optional Shared requires a host Scope")?;
            Resolution::checked_kind(nullable, types, parameter, ResolutionKind::Optional)?
                .render_kind(parameter, scope, ResolutionKind::Optional)?
        };
        let test = if *op == BinOp::Eq {
            "is_none"
        } else {
            "is_some"
        };
        Ok(format!("({handle}).{test}()"))
    })())
}
