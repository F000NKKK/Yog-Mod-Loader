//! Dependency declarations are lowered directly into the host graph.
//! Pairs recursively compose without a fixed dependency count.
use super::super::{Result, authored_name, emit, named_type, native_type, shared_item};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, ExprKind, TypeKind},
};
use yog_script_ids::system::{DI_DEPENDENCIES, DI_DEPENDENCY, SHARED};

/// A leaf dependency preserves its exact bundled Shared identity and qualifier.
pub(super) fn input_type(written: &yog_script_analyze::ast::Type, ty: &Type) -> bool {
    if let (TypeKind::Tuple(written), Type::Tuple(items, _)) = (&written.kind, ty) {
        return written.len() == 2
            && items.len() == 2
            && written
                .iter()
                .zip(items)
                .all(|((w, _), t)| input_type(w, t));
    }
    if let Type::Own(name, items) = ty
        && name == SHARED
        && let [service] = items.as_slice()
    {
        return shared_item(written)
            .is_some_and(|item| authored_name(service).is_ok_and(|name| named_type(item, name)));
    }
    authored_name(ty).is_ok_and(|name| named_type(written, name))
}

pub(super) fn dependency(
    arg: &Arg,
    input: &Type,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<String> {
    let ExprKind::Call { callee, args } = &arg.value.kind else {
        return Err("native DI requires a declared typed dependency".into());
    };
    let (callee, written) = match &callee.kind {
        ExprKind::TypeArgs { expr, args } => (expr.as_ref(), Some(args.as_slice())),
        _ => (callee.as_ref(), None),
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return Err("native DI requires a bundled Dependencies declaration".into());
    };
    let method = types
        .method(&arg.value)
        .ok_or("native DI requires a checked dependency")?;
    if types.of(expr) != Some(&Type::Static(DI_DEPENDENCIES.to_owned(), vec![]))
        || method.owner.as_deref() != Some(DI_DEPENDENCIES)
        || method.owner_arity != 0
        || method.name != name.text
        || method.overload != 0
        || method.generics != method.type_args.len()
        || method.extension
        || method.rest_from.is_some()
        || types.of(&arg.value) != Some(&descriptor(input.clone()))
        || types.conversion(&arg.value).is_some()
        || types.recast(&arg.value).is_some()
        || arg.name.is_some()
        || arg.pass.is_some()
        || written.is_some_and(|written| {
            written.len() != method.type_args.len()
                || !written
                    .iter()
                    .zip(&method.type_args)
                    .all(|(w, t)| input_type(w, t))
        })
    {
        return Err("native DI requires the exact bundled dependency type".into());
    }
    if name.text == "Pair" {
        let (Type::Tuple(items, _), [left, right], [first, second]) =
            (input, method.type_args.as_slice(), args.as_slice())
        else {
            return Err("native DI Pair requires two exact dependency declarations".into());
        };
        let param = |name: &str| Type::Param(name.to_owned());
        let left_param = param("TFirst");
        let right_param = param("TSecond");
        if items.as_slice() != [left.clone(), right.clone()]
            || method.params
                != vec![
                    descriptor(left_param.clone()),
                    descriptor(right_param.clone()),
                ]
            || method.ret
                != descriptor(Type::Tuple(vec![left_param, right_param], vec![None, None]))
        {
            return Err("native DI Pair requires exact bundled tuple types".into());
        }
        let left = dependency(first, left, types, scope)?;
        let right = dependency(second, right, types, scope)?;
        return Ok(format!("({left}, {right})"));
    }
    let (service, key) = match (name.text.as_str(), method.type_args.as_slice()) {
        ("Of", [service]) => (service, None),
        ("Keyed", [service, key]) => (service, Some(key)),
        _ => return Err("unsupported native DI dependency declaration".into()),
    };
    if input != &Type::Own(SHARED.to_owned(), vec![service.clone()])
        || written.is_none()
        || !method.params.is_empty()
        || !args.is_empty()
        || method.ret
            != descriptor(Type::Own(
                SHARED.to_owned(),
                vec![Type::Param("T".to_owned())],
            ))
    {
        return Err("native DI requires the exact bundled leaf type".into());
    }
    let service = native_type(service, scope)?;
    Ok(match key {
        Some(key) => format!(
            "::yog_di::keyed_dependency::<{service}, {}>()",
            native_type(key, scope)?
        ),
        None => format!("::yog_di::dependency::<{service}>()"),
    })
}

fn descriptor(input: Type) -> Type {
    Type::Own(DI_DEPENDENCY.to_owned(), vec![input])
}
