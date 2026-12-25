//! An explicit runtime-linked host scope borrows the existing yog-di graph.
//! There is no generated registry, cache or second lifetime authority.
use yog_script_analyze::{
    Type, Types,
    ast::{Decl, Expr, ExprKind, Method, MethodBody, Modifier, Param, Pass, Stmt, TypeKind},
};
use yog_script_ids::system::{DI_SCOPE, SHARED};

use super::{Result, emit};

pub(super) fn render(
    declaration: &Decl,
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
    visibility: &str,
) -> Result<Option<String>> {
    if !types.library_di_scope() {
        return Ok(None);
    }
    let Some(parameter) = method
        .params
        .iter()
        .find(|parameter| named_type(&parameter.ty, DI_SCOPE))
    else {
        return Ok(None);
    };
    validate_signature(declaration, method, parameter, scope)?;
    let plan = Resolution::checked(returned_expression(method)?, types, &parameter.name.text)?;
    plan.validate_return(method)?;
    let service = native_type(plan.service, scope)?;
    let lookup = match plan.key {
        Some(key) => format!("resolve_keyed::<{service}, {}>()", native_type(key, scope)?),
        None => format!("resolve::<{service}>()"),
    };
    let receiver = emit::ident("v", &parameter.name.text)?;
    let method_name = emit::ident("ys", &method.name.text)?;
    Ok(Some(format!(
        "#[inline]\n{visibility}fn {method_name}({receiver}: &::yog_di::Scope) -> ::yog_di::Arc<{service}> {{\n    {receiver}.{lookup}.unwrap_or_else(|error| panic!(\"{{error}}\"))\n}}\n"
    )))
}

fn validate_signature(
    declaration: &Decl,
    method: &Method,
    param: &Param,
    scope: &emit::Scope<'_>,
) -> Result<()> {
    if !scope.classes.is_some_and(|classes| classes.pending_tasks)
        || method.params.len() != 1
        || param.pass != Some(Pass::In)
        || param.extension
        || param.params
        || param.lifetime.is_some()
        || param.default.is_some()
        || !declaration.has(Modifier::Static)
        || declaration
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Public | Modifier::Private | Modifier::Static))
        || !declaration.attributes.is_empty()
        || !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.requires.is_some()
        || method.explicit.is_some()
    {
        return Err("native DI requires a checked borrowed host Scope and explicit runtime linking (--runtime)".into());
    }
    Ok(())
}

fn returned_expression(method: &Method) -> Result<&Expr> {
    match method.body.as_ref() {
        Some(MethodBody::Expr(value)) => Ok(value),
        Some(MethodBody::Block(block)) => match block.stmts.as_slice() {
            [Stmt::Return(Some(value), _)] => Ok(value),
            _ => Err("native DI host adapter must return the resolved Shared<T> directly".into()),
        },
        _ => Err("native DI host adapter needs a body".into()),
    }
}

struct Resolution<'a> {
    service: &'a Type,
    key: Option<&'a Type>,
}

impl<'a> Resolution<'a> {
    fn checked(value: &Expr, types: &'a Types, parameter: &str) -> Result<Self> {
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native DI requires a direct Scope resolution".into());
        };
        let ExprKind::TypeArgs {
            expr: callee,
            args: written,
        } = &callee.kind
        else {
            return Err("native DI requires written service and qualifier types".into());
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("native DI requires a direct Scope resolution".into());
        };
        let resolved = types
            .method(value)
            .ok_or("native DI requires a resolved method")?;
        let (service, key) = match (name.text.as_str(), resolved.type_args.as_slice()) {
            ("Resolve", [service]) => (service, None),
            ("ResolveKeyed", [service, key]) => (service, Some(key)),
            _ => return Err("native DI requires Resolve<T>() or ResolveKeyed<T, TKey>()".into()),
        };
        if !matches!(&expr.kind, ExprKind::Ident(owner) if owner == parameter)
            || !types.is_local(expr)
            || types.of(expr) != Some(&Type::own(DI_SCOPE))
            || resolved.owner.as_deref() != Some(DI_SCOPE)
            || resolved.owner_arity != 0
            || resolved.name != name.text
            || resolved.extension
            || resolved.generics != resolved.type_args.len()
            || resolved.rest_from.is_some()
            || !args.is_empty()
            || !resolved.params.is_empty()
            || written.len() != resolved.type_args.len()
            || !written
                .iter()
                .zip(&resolved.type_args)
                .all(|(written, ty)| authored_name(ty).is_ok_and(|name| named_type(written, name)))
            || types.conversion(value).is_some()
            || types.recast(value).is_some()
            || types.of(value) != Some(&Type::Own(SHARED.to_owned(), vec![service.clone()]))
        {
            return Err("native DI requires the exact checked bundled Scope resolution".into());
        }
        Ok(Self { service, key })
    }

    fn validate_return(&self, method: &Method) -> Result<()> {
        let item = authored_name(self.service)?;
        let Some(ret) = &method.ret else {
            return Err("native DI requires an explicit Shared<T> return".into());
        };
        if !matches!(&ret.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == SHARED
            && matches!(args.as_slice(), [ty] if named_type(ty, item)))
        {
            return Err("native DI requires the exact declared Shared<T> return".into());
        }
        Ok(())
    }
}

fn named_type(ty: &yog_script_analyze::ast::Type, name: &str) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == name && args.is_empty())
}

fn authored_name(ty: &Type) -> Result<&str> {
    match ty {
        Type::Own(name, args) if args.is_empty() => Ok(name),
        other => emit::local_scalar(other),
    }
}

fn native_type(ty: &Type, scope: &emit::Scope<'_>) -> Result<String> {
    if let Some(name) = scope.class_name(ty).or_else(|| scope.record_name(ty)) {
        Ok(format!("Ys{name}"))
    } else {
        Ok(emit::local_scalar(ty)?.to_owned())
    }
}
