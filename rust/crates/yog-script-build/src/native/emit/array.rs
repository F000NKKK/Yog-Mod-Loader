//! Checked in-place operations on flat scalar arrays.
use super::{Result, Scope, expression, local_scalar, ref_argument, ty};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};
use yog_script_ids::system::ARRAY;

fn operation<'e>(node: &'e Expr, types: &Types) -> Option<&'e str> {
    let ExprKind::Call { callee, .. } = &node.kind else {
        return None;
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    (matches!(name.text.as_str(), "Copy" | "Fill" | "Clear")
        && types.native_static_receiver(expr, ARRAY)
        && types.method(node).is_some_and(|method| {
            method.owner.as_deref() == Some(ARRAY) && method.ret == Type::Void && !method.extension
        }))
    .then_some(name.text.as_str())
}

pub(super) fn is_call(node: &Expr, types: &Types) -> bool {
    operation(node, types).is_some()
}

/// The array place is evaluated before the value, just like the library call.
/// Only this fixed-length intrinsic may borrow an own field; ordinary ref
/// arguments retain their narrower exclusive-local contract.
pub(super) fn fill(
    node: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let op = operation(node, types)?;
    if op == "Copy" {
        return None;
    }
    Some((|| {
        let (target, value) = match (op, args) {
            ("Clear", [target]) => (target, None),
            ("Fill", [target, value]) => (target, Some(value)),
            _ => return Err("unsupported native Array.Fill/Clear overload".into()),
        };
        let Type::Array(item, 1) = ty(types, &target.value)? else {
            return Err("native Array.Fill/Clear requires a flat scalar array".into());
        };
        if target.name.is_some()
            || target.pass != Some(Pass::Ref)
            || types.conversion(&target.value).is_some()
            || types.recast(&target.value).is_some()
        {
            return Err("native Array.Fill/Clear requires an exact ref place".into());
        }
        let scalar = local_scalar(item)?;
        let place = if let Some(field) = scope.instance_field(&target.value, types) {
            if !scope.instance_receiver
                || scope.readonly_receiver
                || scope.readonly_fields.contains(field)
            {
                return Err("native Array.Fill/Clear requires a mutable field".into());
            }
            // A value that can execute arbitrary code could replace the
            // receiver's array in the middle of argument evaluation.
            if value.is_some_and(|arg| !scalar_read(&arg.value, types, scope)) {
                return Err(
                    "native field fill requires a scalar value without side effects".into(),
                );
            }
            format!("&mut {}", expression(&target.value, types, scope)?)
        } else {
            ref_argument(0, args, types, scope)?
        };
        let value = match value {
            Some(arg)
                if arg.name.is_none()
                    && arg.pass.is_none()
                    && types.conversion(&arg.value).is_none()
                    && types.recast(&arg.value).is_none()
                    && ty(types, &arg.value)? == item.as_ref() =>
            {
                expression(&arg.value, types, scope)?
            }
            Some(_) => return Err("native Array.Fill requires an exact scalar value".into()),
            None => "Default::default()".into(),
        };
        Ok(format!(
            "{{ let array: &mut [{scalar}] = {place}; let value: {scalar} = {value}; array.fill(value); }}"
        ))
    })())
}

fn scalar_read(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    use yog_script_analyze::ast::UnOp;
    match &value.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Default(_) => true,
        ExprKind::Ident(_) => types.is_local(value) || scope.instance_field(value, types).is_some(),
        ExprKind::Member { .. } => scope.instance_field(value, types).is_some(),
        ExprKind::Unary {
            op: UnOp::Neg | UnOp::Not | UnOp::BitNot,
            expr,
        }
        | ExprKind::Cast { expr, .. } => scalar_read(expr, types, scope),
        _ => false,
    }
}

pub(super) fn copy(
    node: &Expr,
    args: &[Arg],
    arguments: &[String],
    types: &Types,
) -> Option<Result<String>> {
    if operation(node, types) != Some("Copy") {
        return None;
    }
    Some((|| {
        let (source, destination, indices, length) = match args {
            [source, destination, length] => (source, destination, None, length),
            [source, from, destination, to, length] => {
                (source, destination, Some((from, to)), length)
            }
            _ => return Err("unsupported native Array.Copy overload".into()),
        };
        let exact = |arg: &Arg| {
            arg.name.is_none()
                && types.conversion(&arg.value).is_none()
                && types.recast(&arg.value).is_none()
        };
        let index = |arg: &Arg| {
            exact(arg) && arg.pass.is_none() && types.of(&arg.value) == Some(&Type::I32)
        };
        let source_type = ty(types, &source.value)?;
        let Type::Array(item, 1) = source_type else {
            return Err("native Array.Copy requires flat scalar arrays".into());
        };
        if !exact(source)
            || !exact(destination)
            || source.pass != Some(Pass::In)
            || destination.pass != Some(Pass::Ref)
            || !types.is_local(&source.value)
            || ty(types, &destination.value)? != source_type
            || !index(length)
            || indices.is_some_and(|(from, to)| !index(from) || !index(to))
        {
            return Err(
                "native Array.Copy requires exact independent array borrows and i32 indices".into(),
            );
        }
        let item = local_scalar(item)?;
        let (source, from, destination, to, length) = match arguments {
            [source, destination, length] => (
                source.as_str(),
                "0",
                destination.as_str(),
                "0",
                length.as_str(),
            ),
            [source, from, destination, to, length] => (
                source.as_str(),
                from.as_str(),
                destination.as_str(),
                to.as_str(),
                length.as_str(),
            ),
            _ => unreachable!(),
        };
        // Evaluate each authored argument once. Validate both ranges before
        // mutation, including negative inputs and architecture-width overflow.
        Ok(format!(
            "{{\n\
                 let source: &[{item}] = {source};\n\
                 let from: i32 = {from};\n\
                 let destination: &mut [{item}] = {destination};\n\
                 let to: i32 = {to};\n\
                 let length: i32 = {length};\n\
                 let from = usize::try_from(from).expect(\"negative array source index\");\n\
                 let to = usize::try_from(to).expect(\"negative array destination index\");\n\
                 let length = usize::try_from(length).expect(\"negative array copy length\");\n\
                 let source_end = from.checked_add(length).expect(\"array source range overflow\");\n\
                 let destination_end = to.checked_add(length).expect(\"array destination range overflow\");\n\
                 destination[to..destination_end].copy_from_slice(&source[from..source_end]);\n\
             }}"
        ))
    })())
}
