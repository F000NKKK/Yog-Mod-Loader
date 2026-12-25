//! Constructor injection owns the existing host Arc; reading a dependency
//! later is a borrow of the stored handle, never another container lookup.

use yog_script_analyze::{
    Type, Types,
    ast::{Expr, ExprKind, Param},
};
use yog_script_ids::system::SHARED;

use super::{Result, emit, native_type, shared_item};

pub(in crate::native) fn field_type(
    ty: &yog_script_analyze::ast::Type,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<Option<String>> {
    let Some(item) = shared_item(ty).filter(|_| types.library_di_scope()) else {
        return Ok(None);
    };
    if !scope.classes.is_some_and(|classes| classes.pending_tasks) {
        return Err("native Shared storage requires runtime-backed lowering".into());
    }
    if let Some(classes) = scope.classes {
        classes.uses_di.set(true);
    }
    let item = match scope.sealed_class_decl(item) {
        Some(class) => format!("Ys{class}"),
        None => scope.decl_type(item)?,
    };
    if item.starts_with("Vec<") {
        return Err("native Shared storage requires a concrete class, record or scalar".into());
    }
    Ok(Some(format!("::yog_di::Arc<{item}>")))
}

pub(in crate::native) fn parameter<'a>(
    param: &'a Param,
    types: &Types,
    scope: &mut emit::Scope<'a>,
) -> Result<Option<String>> {
    let Some(declared) = field_type(&param.ty, types, scope)? else {
        return Ok(None);
    };
    if param.pass.is_some()
        || param.extension
        || param.params
        || param.default.is_some()
        || param.lifetime.is_some()
    {
        return Err("native Shared constructor requires an owned parameter".into());
    }
    scope.host_di_owned_parameters.insert(&param.name.text);
    Ok(Some(format!(
        "{}: {declared}",
        emit::ident("v", &param.name.text)?
    )))
}

pub(in crate::native) fn initializer<'a>(
    value: &'a Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
    declared: &str,
) -> Result<(&'a str, String)> {
    let ExprKind::Move(source) = &value.kind else {
        return Err(
            "native Shared field requires an explicit move from its constructor parameter".into(),
        );
    };
    let ExprKind::Ident(name) = &source.kind else {
        return Err("native Shared field requires an owned constructor parameter".into());
    };
    let Some(Type::Own(owner, items)) = types.of(source) else {
        return Err("native Shared constructor requires a checked source".into());
    };
    let [service] = items.as_slice() else {
        return Err("native Shared constructor requires one concrete service".into());
    };
    if owner != SHARED
        || !scope.host_di_owned_parameters.contains(name.as_str())
        || !types.is_local(source)
        || types.of(value) != types.of(source)
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
        || types.conversion(source).is_some()
        || types.recast(source).is_some()
        || format!("::yog_di::Arc<{}>", native_type(service, scope)?) != declared
    {
        return Err("native Shared constructor requires exact owned dependency type".into());
    }
    Ok((name, emit::ident("v", name)?))
}
