//! An explicit runtime-linked host scope borrows the existing yog-di graph.
//! There is no generated registry, cache or second lifetime authority.
use yog_script_analyze::{
    Type, Types,
    ast::{Decl, Expr, ExprKind, Method, MethodBody, Modifier, Param, Pass, Stmt, TypeKind},
};
use yog_script_ids::system::{DI_SCOPE, REGISTRY, SHARED};

use super::{Result, emit};

mod async_resolution;
mod builder;
pub(in crate::native) mod injection;
mod optional;
mod shared;
pub(in crate::native) use shared::{
    argument, borrowed_class, constructor_argument, local, shared_place,
};

pub(super) fn render(
    declaration: &Decl,
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
    visibility: &str,
) -> Result<Option<String>> {
    if let Some(code) = builder::render(declaration, method, types, scope, visibility)? {
        return Ok(Some(code));
    }
    let registry = types
        .library_registry()
        .then(|| {
            method
                .params
                .iter()
                .find(|parameter| named_type(&parameter.ty, REGISTRY))
        })
        .flatten();
    if !types.library_di_scope() && registry.is_none() {
        return Ok(None);
    }
    if let Some(code) = async_resolution::render(declaration, method, types, scope, visibility)? {
        return Ok(Some(code));
    }
    let parameter = method
        .params
        .iter()
        .find(|parameter| named_type(&parameter.ty, DI_SCOPE));
    if parameter.is_some() && !types.library_di_scope() {
        return Err("native host Scope must be the bundled DI scope".into());
    }
    if registry.is_none()
        && parameter.is_none()
        && !method.params.iter().any(|p| shared_item(&p.ty).is_some())
    {
        return Ok(None);
    }
    validate_signature(declaration, method, scope)?;
    let mut method_scope = scope.clone();
    method_scope.host_di_scope = parameter.map(|parameter| parameter.name.text.as_str());
    method_scope.host_scope_binding = parameter.map(|p| Types::binding_id(&p.name));
    if let Some(registry) = registry {
        if !declaration.has(Modifier::Static) || registry.pass != Some(Pass::Ref) {
            return Err("native registration requires static method with ref Registry".into());
        }
        method_scope.host_registry = Some((
            Types::binding_id(&registry.name),
            registry.name.text.as_str(),
        ));
        scope.require_sdk_dependency()?;
    }
    method_scope.instance_receiver = !declaration.has(Modifier::Static);
    method_scope.readonly_receiver = declaration.has(Modifier::Readonly);
    method_scope.host_di_shared_parameters.extend(
        method
            .params
            .iter()
            .filter(|p| shared_item(&p.ty).is_some())
            .map(|p| p.name.text.as_str()),
    );
    let params = parameters(declaration, method, parameter, registry, &method_scope)?;
    let method_name = emit::ident("ys", &method.name.text)?;
    optional::bind_locals(method, types, &mut method_scope)?;
    let returns_handle = method
        .ret
        .as_ref()
        .is_some_and(|ret| shared_item(ret).is_some() || optional::written_item(ret).is_some());
    let (result, code) = if returns_handle {
        shared_result(method, types, &method_scope)?
    } else {
        scalar_body(method, types, &method_scope)?
    };
    // Only the existing single-lookup handle adapters get the inline hint:
    // ordinary consumers can contain loops and multiple lookups.
    let hint = if returns_handle { "#[inline]\n" } else { "" };
    Ok(Some(format!(
        "{hint}{visibility}fn {method_name}({params}) -> {result} {{\n{code}}}\n"
    )))
}

fn shared_result(
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<(String, String)> {
    let parameter = scope
        .host_di_scope
        .ok_or("native Shared return requires a host Scope")?;
    let value = returned_expression(method)?;
    if let Some(item) = method.ret.as_ref().and_then(optional::written_item) {
        let plan = Resolution::checked_kind(value, types, parameter, ResolutionKind::Optional)?;
        if !named_type(item, authored_name(plan.service)?) {
            return Err("native DI requires the exact declared optional Shared return".into());
        }
        let service = native_type(plan.service, scope)?;
        return Ok((
            format!("Option<::yog_di::Arc<{service}>>"),
            format!(
                "    {}\n",
                plan.render_kind(parameter, scope, ResolutionKind::Optional)?
            ),
        ));
    }
    let plan = Resolution::checked(value, types, parameter)?;
    plan.validate_return(method)?;
    let service = native_type(plan.service, scope)?;
    let resolve = plan.render(parameter, scope)?;
    Ok((
        format!("::yog_di::Arc<{service}>"),
        format!("    {resolve}\n"),
    ))
}

fn scalar_body(
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<(String, String)> {
    let result = match method.ret.as_ref() {
        None => "()".to_owned(),
        Some(ty) if named_type(ty, "void") => "()".to_owned(),
        Some(ty) => scalar_decl(ty)?,
    };
    let mut body = emit::Body::new(types, scope, &result);
    match method.body.as_ref() {
        Some(MethodBody::Expr(value)) => body.return_expr(value)?,
        Some(MethodBody::Block(block)) => body.block(block)?,
        _ => return Err("native DI consumer requires a body".into()),
    }
    Ok((result.clone(), body.code))
}

fn scalar_decl(ty: &yog_script_analyze::ast::Type) -> Result<String> {
    let result = emit::decl_type(ty)?;
    if !matches!(
        result.as_str(),
        "i32" | "i64" | "f32" | "f64" | "bool" | "u8"
    ) {
        return Err("native DI consumer requires a scalar".into());
    }
    Ok(result)
}

fn validate_signature(declaration: &Decl, method: &Method, scope: &emit::Scope<'_>) -> Result<()> {
    if !scope.classes.is_some_and(|classes| classes.pending_tasks)
        || !(declaration.has(Modifier::Static) || declaration.has(Modifier::Readonly))
        || declaration.modifiers.iter().any(|m| {
            !matches!(
                m,
                Modifier::Public | Modifier::Private | Modifier::Static | Modifier::Readonly
            )
        })
        || !declaration.attributes.is_empty()
        || !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.requires.is_some()
        || method.explicit.is_some()
    {
        return Err("native DI requires checked borrowed host Scope or Shared inputs and runtime-backed lowering".into());
    }
    Ok(())
}

fn parameters(
    declaration: &Decl,
    method: &Method,
    host: Option<&Param>,
    registry: Option<&Param>,
    scope: &emit::Scope<'_>,
) -> Result<String> {
    let mut params = Vec::new();
    if !declaration.has(Modifier::Static) {
        params.push("&self".to_owned());
    }
    for param in &method.params {
        if param.extension || param.params || param.lifetime.is_some() || param.default.is_some() {
            return Err("native DI requires ordinary parameters".into());
        }
        let name = emit::ident("v", &param.name.text)?;
        if registry.is_some_and(|host| std::ptr::eq(param, host)) {
            params.push(format!("{name}: &mut ::yog_api::Registry"));
        } else if host.is_some_and(|host| std::ptr::eq(param, host)) {
            if param.pass != Some(Pass::In) {
                return Err("native DI requires a borrowed in Scope".into());
            }
            params.push(format!("{name}: &::yog_di::Scope"));
        } else if let Some(item) = shared_item(&param.ty) {
            if param.pass != Some(Pass::In) {
                return Err("native DI Shared parameters require an immutable in borrow".into());
            }
            let service = match scope.sealed_class_decl(item) {
                Some(class) => format!("Ys{class}"),
                None => scope.decl_type(item)?,
            };
            // Only already generated concrete class/record or scalar values
            // belong to this checked host interface.
            if service.starts_with("Vec<") {
                return Err("native DI does not support shared arrays".into());
            }
            params.push(format!("{name}: &::yog_di::Arc<{service}>"));
        } else {
            if param.pass.is_some() {
                return Err("native DI consumers require scalar non-Scope parameters".into());
            }
            let ty = scalar_decl(&param.ty)?;
            params.push(format!("{name}: {ty}"));
        }
    }
    Ok(params.join(", "))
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

#[derive(Clone, Copy)]
enum ResolutionKind {
    Sync,
    Async,
    Probe,
    Optional,
    OptionalAsync,
}

impl ResolutionKind {
    fn result_type(self, service: &Type) -> Type {
        let shared = Type::Own(SHARED.to_owned(), vec![service.clone()]);
        match self {
            Self::Sync => shared,
            Self::Async => Type::Own(yog_script_ids::system::TASK.to_owned(), vec![shared]),
            Self::Probe => Type::Bool,
            Self::Optional => Type::Nullable(Box::new(shared)),
            Self::OptionalAsync => Type::Own(
                yog_script_ids::system::TASK.to_owned(),
                vec![Type::Nullable(Box::new(shared))],
            ),
        }
    }
}

struct Resolution<'a> {
    service: &'a Type,
    key: Option<&'a Type>,
}

impl<'a> Resolution<'a> {
    fn checked(value: &Expr, types: &'a Types, parameter: &str) -> Result<Self> {
        Self::checked_kind(value, types, parameter, ResolutionKind::Sync)
    }

    fn checked_kind(
        value: &Expr,
        types: &'a Types,
        parameter: &str,
        kind: ResolutionKind,
    ) -> Result<Self> {
        let (plan, receiver) = Self::checked_operation(value, types, kind)?;
        if !matches!(&receiver.kind, ExprKind::Ident(owner) if owner == parameter)
            || !types.is_local(receiver)
        {
            return Err("native DI requires a direct borrowed host Scope".into());
        }
        Ok(plan)
    }

    fn checked_operation<'e>(
        value: &'e Expr,
        types: &'a Types,
        kind: ResolutionKind,
    ) -> Result<(Self, &'e Expr)> {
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
        let (service, key) = match (kind, name.text.as_str(), resolved.type_args.as_slice()) {
            (ResolutionKind::Sync, "Resolve", [service])
            | (ResolutionKind::Async, "ResolveAsync", [service])
            | (ResolutionKind::Probe, "IsRegistered", [service])
            | (ResolutionKind::OptionalAsync, "TryResolveAsync", [service])
            | (ResolutionKind::Optional, "TryResolve", [service]) => (service, None),
            (ResolutionKind::Sync, "ResolveKeyed", [service, key])
            | (ResolutionKind::Async, "ResolveKeyedAsync", [service, key])
            | (ResolutionKind::Probe, "IsRegisteredKeyed", [service, key])
            | (ResolutionKind::OptionalAsync, "TryResolveKeyedAsync", [service, key])
            | (ResolutionKind::Optional, "TryResolveKeyed", [service, key]) => (service, Some(key)),
            _ => {
                return Err("native DI requires an exact bundled Scope operation".into());
            }
        };
        if types.of(expr) != Some(&Type::own(DI_SCOPE))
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
            || types.of(value) != Some(&kind.result_type(service))
        {
            return Err("native DI requires the exact checked bundled Scope operation".into());
        }
        Ok((Self { service, key }, expr))
    }

    fn lookup(&self, scope: &emit::Scope<'_>, kind: ResolutionKind) -> Result<String> {
        let service = native_type(self.service, scope)?;
        let (method, suffix) = match kind {
            ResolutionKind::Sync => ("resolve", ""),
            ResolutionKind::Async => ("resolve", "_async"),
            ResolutionKind::Probe => ("is_registered", ""),
            ResolutionKind::Optional => ("try_resolve", ""),
            ResolutionKind::OptionalAsync => ("try_resolve", "_async"),
        };
        match self.key {
            Some(key) => Ok(format!(
                "{method}_keyed{suffix}::<{service}, {}>()",
                native_type(key, scope)?
            )),
            None => Ok(format!("{method}{suffix}::<{service}>()")),
        }
    }

    fn render(&self, parameter: &str, scope: &emit::Scope<'_>) -> Result<String> {
        self.render_kind(parameter, scope, ResolutionKind::Sync)
    }

    fn render_kind(
        &self,
        parameter: &str,
        scope: &emit::Scope<'_>,
        kind: ResolutionKind,
    ) -> Result<String> {
        let lookup = self.lookup(scope, kind)?;
        let receiver = emit::ident("v", parameter)?;
        Ok(format!(
            "{receiver}.{lookup}.unwrap_or_else(|error| panic!(\"{{error}}\"))"
        ))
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

/// A registration probe uses the same checked bundled call provenance as
/// resolution, but renders a direct metadata query without acquiring a handle.
pub(in crate::native) fn expression(
    value: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    if let Some(parameter) = scope.host_di_scope
        && types.method(value).is_some_and(|method| {
            method.owner.as_deref() == Some(DI_SCOPE)
                && matches!(method.name.as_str(), "IsRegistered" | "IsRegisteredKeyed")
        })
    {
        return Some((|| {
            let plan = Resolution::checked_kind(value, types, parameter, ResolutionKind::Probe)?;
            Ok(format!(
                "{}.{}",
                emit::ident("v", parameter)?,
                plan.lookup(scope, ResolutionKind::Probe)?
            ))
        })());
    }
    if let Some(result) = optional::null_test(value, types, scope) {
        return Some(result);
    }
    shared::expression(value, types, scope)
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

fn shared_item(ty: &yog_script_analyze::ast::Type) -> Option<&yog_script_analyze::ast::Type> {
    let TypeKind::Path { path, args } = &ty.kind else {
        return None;
    };
    match (path.as_slice(), args.as_slice()) {
        ([name], [item]) if name.text == SHARED => Some(item),
        _ => None,
    }
}
