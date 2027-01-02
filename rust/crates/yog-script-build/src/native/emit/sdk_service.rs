//! Calls use the original SDK request schema and bus, not a second ABI.
use yog_data::Shape;
use yog_script_analyze::{
    Type, Types,
    ast::{self, Arg, Expr, ExprKind},
    yog::{self, NativeService},
};

use super::{Result, Scope, expression, ident};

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
    let mut fields = service.fields.as_slice();
    let mut values = Vec::with_capacity(fields.len());
    if service.on_handle {
        let [(name, Shape::Str, Type::String), rest @ ..] = fields else {
            return Err("native SDK handle needs an exact string subject field".into());
        };
        let subject = handle_subject(receiver, types, scope)?;
        values.push((name.as_str(), subject, false));
        fields = rest;
    } else if !group_path(receiver, types) {
        return Err("native static SDK service requires a group reference".into());
    }
    if args.len() != fields.len() {
        return Err("native SDK calls require all request fields".into());
    }
    for ((name, shape, ty), arg) in fields.iter().zip(args) {
        let value = argument(arg, shape, ty, types, scope)?;
        values.push((name.as_str(), value, yog::bounded_integer(shape).is_some()));
    }
    let reply = reply(&service.reply)?;
    uses_sdk.set(true);
    // Evaluate every source argument once and in source order before deciding
    // whether the complete request is in range. No wrapped/truncated value
    // ever reaches the provider; the SDK default matches a rejected request.
    let checked = values.iter().any(|(_, _, bounded)| *bounded);
    let mut setup = String::new();
    let mut conversions = Vec::new();
    let mut patterns = Vec::new();
    let fields = values
        .into_iter()
        .enumerate()
        .map(|(i, (name, value, bounded))| {
            if !checked {
                return format!("{name}: {value}");
            }
            let local = format!("__ys_sdk_{i}");
            setup.push_str(&format!("let {local} = {value}; "));
            if bounded {
                conversions.push(format!("::core::convert::TryInto::try_into({local}),"));
                patterns.push(format!("Ok({local}),"));
            }
            format!("{name}: {local}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let call = format!(
        "(::yog_api::call(&{} {{ {fields} }}).unwrap_or_default(){reply})",
        service.rust_type
    );
    if checked {
        let conversions = conversions.join(" ");
        let patterns = patterns.join(" ");
        Ok(format!(
            "({{ {setup}match ({conversions}) {{ ({patterns}) => {call}, _ => ::core::default::Default::default() }} }})"
        ))
    } else {
        Ok(call)
    }
}

/// The same checked subject catalogue used by the JVM represents a handle by
/// an immutable key, not another host object. The stored text is independent
/// of subsequent assignments to the source string.
pub(super) fn handle_local(
    declared: Option<&ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let Type::Yog(group) = types.of(value)? else {
        return None;
    };
    if !yog::is_handle(group) {
        return None;
    }
    Some((|| {
        if mutable
            || declared.is_some_and(|ty| types.written_yog(ty) != Some(group.as_str()))
            || types.conversion(value).is_some()
            || types.recast(value).is_some()
        {
            return Err("native SDK handle requires immutable exact storage".into());
        }
        // Do not introduce local aliases or implicit copies of handle owners.
        constructor_subject(value, types, scope)
    })())
}

pub(super) fn handle_binding(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    types
        .local_binding(value)
        .is_some_and(|id| scope.sdk_handle_locals.contains(&id))
}

fn handle_subject(value: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if handle_binding(value, types, scope) {
        let ExprKind::Ident(name) = &value.kind else {
            return Err("native SDK handle receiver must name its checked owner".into());
        };
        if types.conversion(value).is_some() || types.recast(value).is_some() {
            return Err("native SDK handle receiver requires its exact checked type".into());
        }
        // The wire request owns its String; reuse the original handle key
        // without moving its local owner or evaluating its constructor again.
        return Ok(format!("{}.as_str().to_owned()", ident("v", name)?));
    }
    constructor_subject(value, types, scope)
}

fn constructor_subject(value: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    let args = positional_constructor(value, 1)?;
    argument(&args[0], &Shape::Str, &Type::String, types, scope)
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
        || arg.pass != matches!(shape, Shape::Bytes).then_some(ast::Pass::In)
        || types.of(&arg.value) != Some(ty)
        || types.conversion(&arg.value).is_some()
        || types.recast(&arg.value).is_some()
    {
        return Err("native SDK argument requires its exact checked type".into());
    }
    match shape {
        Shape::Str => match super::text::concatenate(&arg.value, types, scope) {
            Some(owned) => owned,
            None => Ok(format!(
                "({}).to_owned()",
                expression(&arg.value, types, scope)?
            )),
        },
        Shape::Bytes => {
            let slice = super::collections::contiguous_slice(&arg.value, &Type::U8, types, scope)?;
            Ok(format!("({slice}).to_vec()"))
        }
        Shape::Struct(s) if s.name == "BlockPos" => expression(&arg.value, types, scope),
        Shape::Bool | Shape::Float { .. } => expression(&arg.value, types, scope),
        Shape::Int { min, max }
            if (*min, *max) == (i64::from(i32::MIN), i64::from(i32::MAX))
                || (*min, *max) == (i64::MIN, i64::MAX)
                || yog::bounded_integer(shape).is_some() =>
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
        Shape::List(inner) if super::sdk_record::supported_list_item(&inner()) => Ok(String::new()),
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
