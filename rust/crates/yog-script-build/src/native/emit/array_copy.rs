//! Checked copies between independent flat scalar array borrows.
use super::{Result, local_scalar, ty};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};
use yog_script_ids::system::ARRAY;

pub(super) fn is_call(node: &Expr, types: &Types) -> bool {
    let ExprKind::Call { callee, .. } = &node.kind else {
        return false;
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return false;
    };
    name.text == "Copy"
        && types.native_static_receiver(expr, ARRAY)
        && types.method(node).is_some_and(|method| {
            method.owner.as_deref() == Some(ARRAY) && method.ret == Type::Void && !method.extension
        })
}

pub(super) fn call(
    node: &Expr,
    args: &[Arg],
    arguments: &[String],
    types: &Types,
) -> Option<Result<String>> {
    if !is_call(node, types) {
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
