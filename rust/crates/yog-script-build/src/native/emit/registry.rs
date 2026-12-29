//! Registry borrows the SDK's actual host authority, never a new service table.
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};
use yog_script_ids::system::{DI_SCOPE, REGISTRY};

use super::{Result, Scope, expression, ident};

pub(super) fn call(
    call: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let (binding, parameter) = scope.host_registry?;
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    if types.local_binding(expr) != Some(binding) {
        return None;
    }
    Some((|| {
        let method = types
            .method(call)
            .ok_or("native Registry requires a checked call")?;
        let (operation, count) = match name.text.as_str() {
            "RegisterMenuEntry" => ("register_menu_entry", 2),
            "AddBiomeFeature" => ("add_biome_feature", 3),
            _ => return Err("unsupported native Registry operation".into()),
        };
        if !types.library_registry()
            || types.of(expr) != Some(&Type::own(REGISTRY))
            || method.owner.as_deref() != Some(REGISTRY)
            || method.owner_arity != 0
            || method.name != name.text
            || method.overload != 0
            || method.generics != 0
            || method.extension
            || method.rest_from.is_some()
            || method.params != vec![Type::String; count]
            || method.ret != Type::Void
            || types.of(call) != Some(&Type::Void)
            || args.len() != count
            || args.iter().any(|arg| {
                arg.name.is_some()
                    || arg.pass.is_some()
                    || types.of(&arg.value) != Some(&Type::String)
                    || types.conversion(&arg.value).is_some()
                    || types.recast(&arg.value).is_some()
            })
        {
            return Err("native Registry requires its exact checked SDK signature".into());
        }
        let args = args
            .iter()
            .map(|arg| expression(&arg.value, types, scope))
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        Ok(format!("{}.{operation}({args})", ident("v", parameter)?))
    })())
}

/// Only an explicit reborrow of the original checked parameter may be forwarded.
pub(super) fn forward(arg: &Arg, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let binding = types.local_binding(&arg.value)?;
    let (name, pass, ty) = if let Some((original, name)) = scope.host_registry
        && binding == original
    {
        (name, Pass::Ref, REGISTRY)
    } else if scope.host_scope_binding == Some(binding) {
        (scope.host_di_scope?, Pass::In, DI_SCOPE)
    } else {
        return None;
    };
    Some((|| {
        if arg.pass != Some(pass)
            || arg.name.is_some()
            || types.of(&arg.value) != Some(&Type::own(ty))
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
        {
            return Err("native host context requires an exact explicit reborrow".into());
        }
        let name = ident("v", name)?;
        Ok(if pass == Pass::Ref {
            format!("&mut *{name}")
        } else {
            name
        })
    })())
}
