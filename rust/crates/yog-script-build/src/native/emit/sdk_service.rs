//! Calls use the original SDK request schema and bus, not a second ABI.
use yog_data::Shape;
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Expr, ExprKind},
    yog::{self, NativeService},
};

use super::{Result, Scope, expression};

pub(super) fn call(
    e: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Member {
        expr: receiver,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    let Type::Yog(group) = types.of(receiver)? else {
        return None;
    };
    // Author-defined extensions use their own checked lowering.
    if types.method(e).is_some_and(|method| method.extension) {
        return None;
    }
    let service = yog::native_service(group, &name.text)?;
    Some(render(e, receiver, args, types, scope, service))
}

fn render(
    e: &Expr,
    receiver: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
    service: NativeService,
) -> Result<String> {
    let Some(uses_sdk) = scope.host_services else {
        return Err(
            "native SDK calls require a stateless mod scope (no instance lock held)".into(),
        );
    };
    if types.of(e) != Some(&service.result) {
        return Err("native SDK service result must match its exact checked type".into());
    }
    let mut values = Vec::new();
    if service.on_handle {
        // A JVM handle is its subject string; the native borrow is consumed
        // into the request, never stored as a host object or retained.
        let handle = positional_constructor(receiver, 1)
            .map_err(|detail| format!("{}: {detail}", service.rust_type))?;
        values.push(&handle[0]);
    } else if !group_path(receiver, types) {
        return Err("native static SDK service requires a group reference".into());
    }
    values.extend(args);
    if values.len() != service.fields.len() {
        return Err("native SDK calls require all request fields".into());
    }
    let fields = service
        .fields
        .iter()
        .zip(values)
        .map(|((name, shape, ty), arg)| {
            let value = argument(arg, shape, ty, types, scope)?;
            Ok(format!("{name}: {value}"))
        })
        .collect::<Result<Vec<_>>>()?
        .join(", ");
    let reply = reply(&service.reply)?;
    uses_sdk.set(true);
    Ok(format!(
        "(::yog_api::call(&{} {{ {fields} }}).unwrap_or_default(){reply})",
        service.rust_type
    ))
}

fn group_path(expr: &Expr, types: &Types) -> bool {
    match &expr.kind {
        ExprKind::Ident(_) => !types.is_local(expr),
        ExprKind::Member {
            expr, safe: false, ..
        } => group_path(expr, types),
        _ => false,
    }
}

fn positional_constructor(expr: &Expr, count: usize) -> Result<&[Arg]> {
    match &expr.kind {
        ExprKind::New {
            args: Some(args),
            init,
            items,
            ..
        } if args.len() == count
            && init.is_empty()
            && items.is_empty()
            && args
                .iter()
                .all(|arg| arg.name.is_none() && arg.pass.is_none()) =>
        {
            Ok(args)
        }
        _ => Err("native SDK handle or position requires an exact positional constructor".into()),
    }
}

fn argument(
    arg: &Arg,
    shape: &Shape,
    ty: &Type,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if arg.name.is_some()
        || arg.pass.is_some()
        || types.of(&arg.value) != Some(ty)
        || types.conversion(&arg.value).is_some()
        || types.recast(&arg.value).is_some()
    {
        return Err("native SDK argument requires its exact checked type".into());
    }
    match shape {
        Shape::Str => Ok(format!(
            "({}).to_owned()",
            expression(&arg.value, types, scope)?
        )),
        Shape::Struct(s) if s.name == "BlockPos" => {
            if matches!(arg.value.kind, ExprKind::New { .. }) {
                let args = positional_constructor(&arg.value, 3)?;
                let fields = args
                    .iter()
                    .map(|a| {
                        if types.of(&a.value) != Some(&Type::I32) {
                            return Err(
                                "native block position requires exact i32 coordinates".into()
                            );
                        }
                        expression(&a.value, types, scope)
                    })
                    .collect::<Result<Vec<_>>>()?
                    .join(", ");
                Ok(format!("::yog_api::BlockPos::new({fields})"))
            } else {
                // Only checked event projections currently supply this SDK type.
                expression(&arg.value, types, scope)
            }
        }
        Shape::Bool | Shape::Float { .. } => expression(&arg.value, types, scope),
        Shape::Int { min, max }
            if (*min, *max) == (i64::from(i32::MIN), i64::from(i32::MAX))
                || (*min, *max) == (i64::MIN, i64::MAX) =>
        {
            expression(&arg.value, types, scope)
        }
        _ => Err("native SDK request field layout is not supported".into()),
    }
}

fn reply(shape: &Shape) -> Result<String> {
    match shape {
        Shape::Bool | Shape::Float { .. } => Ok(String::new()),
        Shape::Int { min, max }
            if (*min, *max) == (i64::from(i32::MIN), i64::from(i32::MAX))
                || (*min, *max) == (i64::MIN, i64::MAX) =>
        {
            Ok(String::new())
        }
        Shape::Optional(inner) => match &inner() {
            // The decoded Option owns its string. A local may borrow its
            // contents only after checked non-null narrowing.
            Shape::Str => Ok(String::new()),
            Shape::Struct(record) if super::sdk_record::supported(record) => Ok(String::new()),
            Shape::Int { min: 0, max: 255 } => Ok(".map(i32::from)".into()),
            Shape::Int {
                min: 0,
                max: 4294967295,
            } => Ok(".map(i64::from)".into()),
            shape @ (Shape::Bool | Shape::Int { .. } | Shape::Float { .. }) => reply(shape),
            _ => Err("native SDK optional reply layout is not supported".into()),
        },
        _ => Err("native SDK reply layout is not supported".into()),
    }
}
