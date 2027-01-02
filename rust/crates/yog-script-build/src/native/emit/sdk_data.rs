//! Owned, immutable Yog Data values use the real SDK carrier. This first
//! slice supports exact numeric construction and borrowed scalar projection.
use super::{Result, Scope, expression, ident};
use yog_script_analyze::{
    Type, Types,
    ast::{self, Arg, Expr, ExprKind},
};
use yog_script_ids::system::DATA_VALUE;

pub(super) fn is_value(ty: &Type, types: &Types) -> bool {
    types.library_native_static(DATA_VALUE)
        && matches!(ty, Type::Own(name, args) if name == DATA_VALUE && args.is_empty())
}

fn numeric(ty: &Type) -> Option<(&'static str, &'static str)> {
    Some(match ty {
        Type::I8 => ("Byte", "try_byte"),
        Type::I16 => ("Short", "try_short"),
        Type::I32 => ("Int", "try_int"),
        Type::I64 => ("Long", "try_long"),
        Type::F32 => ("Float", "try_float"),
        Type::F64 => ("Double", "try_double"),
        _ => return None,
    })
}

pub(super) fn local(
    declared: Option<&ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    if !is_value(types.of(value)?, types) {
        return None;
    }
    Some((|| {
        if mutable || declared.is_some_and(|ty| types.written_native(ty) != Some(DATA_VALUE)) {
            return Err("native Yog Data requires immutable exact storage".into());
        }
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native Yog Data local requires a fresh value".into());
        };
        call(value, callee, args, types, scope)
            .ok_or("native Yog Data local requires a checked factory")?
    })())
}

pub(super) fn call(
    e: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let method = types.method(e)?;
    if !types.library_native_static(DATA_VALUE)
        || method.owner.as_deref() != Some(DATA_VALUE)
        || method.extension
    {
        return None;
    }
    let ExprKind::Member {
        expr: receiver,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    Some((|| {
        if method.owner_arity != 0
            || method.generics != 0
            || method.rest_from.is_some()
            || types.conversion(e).is_some()
            || types.recast(e).is_some()
        {
            return Err("unsupported native Yog Data call".into());
        }
        scope.require_sdk_dependency()?;
        if name.text == "Of" && types.native_static_receiver(receiver, DATA_VALUE) {
            let [arg] = args else {
                return Err("Yog Data factory requires one exact scalar".into());
            };
            let ty = types.of(&arg.value).ok_or("unchecked Yog Data argument")?;
            let (variant, _) = numeric(ty).ok_or("unsupported Yog Data numeric kind")?;
            if !is_value(types.of(e).ok_or("unchecked Yog Data result")?, types)
                || method.taken.as_slice() != std::slice::from_ref(ty)
                || arg.pass.is_some()
                || arg.name.is_some()
            {
                return Err("Yog Data factory requires its exact checked scalar".into());
            }
            return Ok(format!(
                "::yog_api::DataValue::{variant}({})",
                expression(&arg.value, types, scope)?
            ));
        }
        let Type::Nullable(item) = types.of(e).ok_or("unchecked Yog Data result")? else {
            return Err("Yog Data projection requires an exact nullable scalar".into());
        };
        let (variant, accessor) = numeric(item).ok_or("unsupported Yog Data projection")?;
        if name.text != format!("Try{variant}")
            || !args.is_empty()
            || !types.of(receiver).is_some_and(|ty| is_value(ty, types))
        {
            return Err("unsupported native Yog Data projection".into());
        }
        let carrier = if let ExprKind::Ident(name) = &receiver.kind
            && types
                .local_binding(receiver)
                .is_some_and(|id| scope.sdk_data_locals.contains(&id))
        {
            ident("v", name)?
        } else if let ExprKind::Call { callee, args } = &receiver.kind {
            call(receiver, callee, args, types, scope)
                .ok_or("Yog Data projection requires a checked owner")??
        } else {
            return Err("Yog Data projection requires a checked owner".into());
        };
        Ok(format!("({carrier}).{accessor}()"))
    })())
}
