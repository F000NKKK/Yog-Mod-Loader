//! Checked borrowed service projection over the one host Arc.
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Binding, Expr, ExprKind, Param, Pass, Stmt, TypeKind},
};
use yog_script_ids::{clr::TUPLE_ITEM, members::VALUE, system::SHARED};

use super::{Resolution, Result, authored_name, emit, named_type};

/// A local owns exactly one host-provided Arc. Disallow aliasing, mutable
/// replacement and a second representation of Shared.
pub(in crate::native) fn local(
    statement: &Stmt,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<Option<String>> {
    let Some(parameter) = scope.host_di_scope else {
        return Ok(None);
    };
    let Stmt::Local {
        ty: declared,
        binding: Binding::One(name),
        value: Some(value),
        mutable,
    } = statement
    else {
        return Ok(None);
    };
    if let Some(code) = super::optional::local(statement, types, scope, parameter)? {
        return Ok(Some(code));
    }
    let Some(Type::Own(owner, items)) = types.of(value) else {
        return Ok(None);
    };
    if owner != SHARED {
        return Ok(None);
    }
    let [service] = items.as_slice() else {
        return Err("native DI needs one shared service".into());
    };
    if scope.host_di_shared_parameters.contains(name.text.as_str()) || *mutable || declared.as_ref().is_some_and(|declared| {
        !matches!(&declared.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == SHARED
            && matches!(args.as_slice(), [item] if authored_name(service).is_ok_and(|name| named_type(item, name))))
    }) {
        return Err("native DI requires an immutable exact Shared local".into());
    }
    let resolution = Resolution::checked(value, types, parameter)?;
    Ok(Some(format!(
        "let {} = {};\n",
        emit::ident("v", &name.text)?,
        resolution.render(parameter, scope)?
    )))
}

/// The borrowed view cannot escape or mutate a sealed service. The ordinary
/// native expression/method emitter consumes exactly this receiver.
fn shared_value<'e, 't>(
    value: &'e Expr,
    types: &'t Types,
    scope: &emit::Scope<'_>,
) -> Option<(&'e Expr, &'t Type)> {
    if !enabled(scope) {
        return None;
    }
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &value.kind
    else {
        return None;
    };
    if name.text != VALUE || types.conversion(value).is_some() || types.recast(value).is_some() {
        return None;
    }
    let Type::Own(owner, items) = types.of(expr)? else {
        return None;
    };
    let [service] = items.as_slice() else {
        return None;
    };
    (owner == SHARED && types.of(value) == Some(service)).then_some((expr, service))
}

pub(in crate::native) fn borrowed_class<'a>(
    value: &Expr,
    types: &'a Types,
    scope: &emit::Scope<'_>,
) -> Option<&'a str> {
    let (_, service) = shared_value(value, types, scope)?;
    scope.class_name(service)
}

pub(in crate::native) fn expression(
    value: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    let (receiver, service) = shared_value(value, types, scope)?;
    Some((|| {
        let rendered = handle(receiver, types, scope)?;
        let deref = if borrowed_parameter(receiver, types, scope) {
            "**"
        } else {
            "*"
        };
        if scope.class_name(service).is_some() {
            Ok(format!("(&{deref}({rendered}))"))
        } else {
            if scope.record_name(service).is_none() {
                emit::local_scalar(service)?;
            }
            Ok(format!("({deref}({rendered}))"))
        }
    })())
}

pub(in crate::native) fn shared_place(
    value: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> bool {
    if !enabled(scope) {
        return false;
    }
    shared_value(value, types, scope).is_some()
        || match &value.kind {
            ExprKind::Member { expr, .. } | ExprKind::Index { expr, .. } => {
                shared_place(expr, types, scope)
            }
            _ => false,
        }
}

fn enabled(scope: &emit::Scope<'_>) -> bool {
    scope.host_di_scope.is_some()
        || !scope.host_di_shared_parameters.is_empty()
        || !scope.host_di_factory_inputs.is_empty()
        || !scope.host_di_owned_locals.is_empty()
        || !scope.host_di_optional_locals.is_empty()
        || (scope.instance_receiver && !scope.host_di_shared_fields.is_empty())
}

fn borrowed_parameter(value: &Expr, types: &Types, scope: &emit::Scope<'_>) -> bool {
    matches!(&value.kind, ExprKind::Ident(name)
        if (scope.host_di_shared_parameters.contains(name.as_str())
            || scope.host_di_optional_locals.contains(name.as_str())) && types.is_local(value))
}

/// The checked factory input is owned by this invocation. Only exact
/// tuple projections can select a dependency handle, never an arbitrary
/// getter or a local with a matching spelling.
fn factory_place(value: &Expr, types: &Types, scope: &emit::Scope<'_>) -> Option<String> {
    if types.conversion(value).is_some() || types.recast(value).is_some() {
        return None;
    }
    match &value.kind {
        ExprKind::Ident(name) => {
            let input = scope
                .host_di_factory_inputs
                .get(&types.local_binding(value)?)?;
            (types.of(value)? == input)
                .then(|| emit::ident("v", name).ok())
                .flatten()
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } => {
            let Type::Tuple(items, names) = types.of(expr)? else {
                return None;
            };
            let index = names
                .iter()
                .position(|n| n.as_deref() == Some(&name.text))
                .or_else(|| {
                    name.text
                        .strip_prefix(TUPLE_ITEM)?
                        .parse::<usize>()
                        .ok()?
                        .checked_sub(1)
                })?;
            if items.get(index)? != types.of(value)? {
                return None;
            }
            Some(format!("{}.{}", factory_place(expr, types, scope)?, index))
        }
        _ => None,
    }
}

fn handle(receiver: &Expr, types: &Types, scope: &emit::Scope<'_>) -> Result<String> {
    if let Some(place) = factory_place(receiver, types, scope) {
        return Ok(place);
    }
    if scope.instance_receiver
        && let Some(field) = scope.instance_field(receiver, types)
        && scope.host_di_shared_fields.contains(field)
    {
        return Ok(format!("self.{}", emit::ident("f", field)?));
    }
    if let ExprKind::Ident(name) = &receiver.kind
        && types.is_local(receiver)
        && scope.host_di_optional_locals.contains(name)
    {
        return Ok(format!(
            "{}.as_ref().expect(\"checked non-null Shared\")",
            emit::ident("v", name)?
        ));
    }
    if let ExprKind::Ident(name) = &receiver.kind
        && types.is_local(receiver)
        && (scope.host_di_scope.is_some()
            || scope.host_di_owned_locals.contains(name.as_str())
            || borrowed_parameter(receiver, types, scope))
    {
        emit::ident("v", name)
    } else {
        let parameter = scope
            .host_di_scope
            .ok_or("native DI requires a host Scope")?;
        Resolution::checked(receiver, types, parameter)?.render(parameter, scope)
    }
}

/// A checked in Shared argument borrows the exact host Arc, never clones it.
pub(in crate::native) fn argument(
    arg: &Arg,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    if !enabled(scope)
        || !matches!(types.of(&arg.value), Some(Type::Own(owner, items)) if owner == SHARED && items.len() == 1)
    {
        return None;
    }
    Some((|| {
        if arg.pass != Some(Pass::In)
            || arg.name.is_some()
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
        {
            return Err("native Shared arguments require an exact immutable in borrow".into());
        }
        let receiver = handle(&arg.value, types, scope)?;
        if borrowed_parameter(&arg.value, types, scope) {
            Ok(receiver)
        } else {
            Ok(format!("&({receiver})"))
        }
    })())
}

/// Transfer an independently resolved local directly into a checked native
/// constructor. A borrowed handle or a field is never implicitly cloned.
pub(in crate::native) fn constructor_argument(
    arg: &Arg,
    param: &Param,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    let written = super::shared_item(&param.ty)?;
    Some((|| {
        let Some(Type::Own(owner, items)) = types.of(&arg.value) else {
            return Err("native Shared constructor needs a checked service".into());
        };
        let [service] = items.as_slice() else {
            return Err("native Shared constructor needs one concrete service".into());
        };
        let place = factory_place(&arg.value, types, scope);
        let local = match &arg.value.kind {
            ExprKind::Ident(name)
                if types.is_local(&arg.value)
                    && (scope.host_di_scope.is_some()
                        || scope.host_di_owned_locals.contains(name.as_str())) =>
            {
                Some(name)
            }
            _ => None,
        };
        if (place.is_none() && local.is_none())
            || !types.library_di_scope()
            || owner != SHARED
            || !named_type(written, authored_name(service)?)
            || arg.pass != Some(Pass::Move)
            || param.pass.is_some()
            || arg.name.is_some()
            || param.params
            || param.default.is_some()
            || borrowed_parameter(&arg.value, types, scope)
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
        {
            return Err(
                "native Shared constructor requires an explicit move of an exact owned local"
                    .into(),
            );
        }
        super::injection::field_type(&param.ty, types, scope)?
            .ok_or("native Shared constructor requires explicit runtime linking")?;
        match place {
            Some(place) => Ok(place),
            None => emit::ident("v", local.expect("checked owned local")),
        }
    })())
}
