//! Lower checked composition declarations to the existing native DI builder.
//! No generated service table or independent lifetime/cache is introduced.
use std::fmt::Write as _;
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Decl, Expr, ExprKind, LambdaBody, Method, MethodBody, Modifier, Pass, Stmt},
};
use yog_script_ids::system::{DI_BUILDER, DI_DEPENDENCIES, DI_DEPENDENCY, DI_LIFETIME, SHARED};

use super::{
    Result, authored_name, emit, named_type, native_type, shared_item, validate_signature,
};

pub(super) fn render(
    declaration: &Decl,
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
    visibility: &str,
) -> Result<Option<String>> {
    if !types.library_di_builder() || !method.params.iter().any(|p| named_type(&p.ty, DI_BUILDER)) {
        return Ok(None);
    }
    validate_signature(declaration, method, scope)?;
    let [parameter] = method.params.as_slice() else {
        return Err("native DI composition requires one borrowed builder".into());
    };
    if !declaration.has(Modifier::Static)
        || parameter.pass != Some(Pass::Ref)
        || parameter.extension
        || parameter.params
        || parameter.lifetime.is_some()
        || parameter.default.is_some()
        || method
            .ret
            .as_ref()
            .is_some_and(|ty| !named_type(ty, "void"))
    {
        return Err("native DI composition requires static void with ref ContainerBuilder".into());
    }
    let Some(MethodBody::Block(block)) = method.body.as_ref() else {
        return Err("native DI composition requires a method body".into());
    };
    let receiver = if block.stmts.is_empty() {
        emit::ident("_v", &parameter.name.text)?
    } else {
        emit::ident("v", &parameter.name.text)?
    };
    let mut code = format!(
        "{visibility}fn {}({receiver}: &mut ::yog_di::ContainerBuilder) {{\n",
        emit::ident("ys", &method.name.text)?
    );
    for statement in &block.stmts {
        let Stmt::Expr(call) = statement else {
            return Err("native DI composition currently requires direct registrations".into());
        };
        let binding = Types::binding_id(&parameter.name);
        if let Some(forwarded) = forward(call, binding, types, scope, &receiver)? {
            writeln!(code, "    {forwarded};").expect("write string");
        } else {
            let registration = registration(call, binding, types, scope)?;
            writeln!(code, "    {receiver}.{registration};").expect("write string");
        }
    }
    code.push_str("}\n");
    Ok(Some(code))
}

/// A composition method may delegate the same borrowed builder to an authored
/// project method. It cannot capture the builder in a factory or alias it.
fn forward(
    value: &Expr,
    binding: usize,
    types: &Types,
    scope: &emit::Scope<'_>,
    receiver: &str,
) -> Result<Option<String>> {
    let ExprKind::Call { callee, args } = &value.kind else {
        return Ok(None);
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return Ok(None);
    };
    let ExprKind::Ident(owner) = &expr.kind else {
        return Ok(None);
    };
    if types.is_local(expr) {
        return Ok(None);
    }
    let method = types
        .method(value)
        .ok_or("native DI composition requires a checked helper")?;
    let [arg] = args.as_slice() else {
        return Err("native DI helper requires one borrowed builder".into());
    };
    if types.of(expr) != Some(&Type::Static(owner.clone(), vec![]))
        || method.owner.as_deref() != Some(owner)
        || method.owner_arity != 0
        || method.name != name.text
        || method.overload != 0
        || method.generics != 0
        || method.extension
        || method.rest_from.is_some()
        || method.params != vec![Type::own(DI_BUILDER)]
        || method.ret != Type::Void
        || types.of(value) != Some(&Type::Void)
        || arg.name.is_some()
        || arg.pass != Some(Pass::Ref)
        || types.local_binding(&arg.value) != Some(binding)
        || types.of(&arg.value) != Some(&Type::own(DI_BUILDER))
        || !scope.classes.is_some_and(|classes| {
            classes
                .static_methods
                .get(owner.as_str())
                .is_some_and(|methods| methods.contains(name.text.as_str()))
        })
    {
        return Err("native DI helper requires an exact checked project builder reborrow".into());
    }
    Ok(Some(format!(
        "Ys{owner}::{}(&mut *{receiver})",
        emit::ident("ys", &name.text)?
    )))
}

fn registration(
    value: &Expr,
    binding: usize,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<String> {
    let ExprKind::Call { callee, args } = &value.kind else {
        return Err("native DI requires a direct builder registration".into());
    };
    let ExprKind::TypeArgs {
        expr: callee,
        args: written,
    } = &callee.kind
    else {
        return Err("native DI requires written service types".into());
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return Err("native DI requires a direct builder registration".into());
    };
    let resolved = types
        .method(value)
        .ok_or("native DI requires a checked registration")?;
    let (service, key, input) = match (name.text.as_str(), resolved.type_args.as_slice()) {
        ("Register", [service]) => (service, None, None),
        ("RegisterKeyed", [service, key]) => (service, Some(key), None),
        ("Register", [service, input]) => (service, None, Some(input)),
        ("RegisterKeyed", [service, key, input]) => (service, Some(key), Some(input)),
        _ => return Err("unsupported native DI registration operation".into()),
    };
    let (lifetime, dependencies, factory) = match (input, args.as_slice()) {
        (None, [lifetime, factory]) => (lifetime, None, factory),
        (Some(input), [lifetime, dependencies, factory]) => {
            (lifetime, Some((dependencies, input)), factory)
        }
        _ => return Err("native DI requires lifetime, declared dependencies and a factory".into()),
    };
    if types.local_binding(expr) != Some(binding)
        || types.of(expr) != Some(&Type::own(DI_BUILDER))
        || resolved.owner.as_deref() != Some(DI_BUILDER)
        || resolved.owner_arity != 0
        || resolved.name != name.text
        || resolved.extension
        || resolved.generics != resolved.type_args.len()
        || resolved.rest_from.is_some()
        || resolved.params.len() != args.len()
        || resolved.ret != Type::Void
        || types.of(value) != Some(&Type::Void)
        || written.len() != resolved.type_args.len()
        || !written
            .iter()
            .zip(&resolved.type_args)
            .all(|(written, ty)| input_type(written, ty))
        || args
            .iter()
            .any(|arg| arg.name.is_some() || arg.pass.is_some())
    {
        return Err("native DI requires exact checked bundled builder registration".into());
    }
    let lifetime = lifetime_value(&lifetime.value, types)?;
    let (dependencies, input) = match dependencies {
        Some((arg, input)) => (dependency(arg, input, types, scope)?, Some(input)),
        None => ("()".to_owned(), None),
    };
    let (binding, value) = factory_value(factory, service, input, types, scope)?;
    let ty = native_type(service, scope)?;
    let call = match key {
        Some(key) => format!("register_keyed::<{ty}, {}, _, _>", native_type(key, scope)?),
        None => format!("register::<{ty}, _, _>"),
    };
    Ok(format!(
        "{call}(::yog_di::Lifetime::{lifetime}, {dependencies}, |{binding}| ::yog_di::Arc::new({value})).unwrap_or_else(|error| panic!(\"{{error}}\"))"
    ))
}

/// A leaf dependency preserves its exact bundled Shared identity and qualifier.
fn input_type(written: &yog_script_analyze::ast::Type, ty: &Type) -> bool {
    if let Type::Own(name, items) = ty
        && name == SHARED
        && let [service] = items.as_slice()
    {
        return shared_item(written)
            .is_some_and(|item| authored_name(service).is_ok_and(|name| named_type(item, name)));
    }
    authored_name(ty).is_ok_and(|name| named_type(written, name))
}

fn dependency(arg: &Arg, input: &Type, types: &Types, scope: &emit::Scope<'_>) -> Result<String> {
    let ExprKind::Call { callee, args } = &arg.value.kind else {
        return Err("native DI requires a declared typed dependency".into());
    };
    let ExprKind::TypeArgs {
        expr: callee,
        args: written,
    } = &callee.kind
    else {
        return Err("native DI requires written dependency types".into());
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
    let (service, key) = match (name.text.as_str(), method.type_args.as_slice()) {
        ("Of", [service]) => (service, None),
        ("Keyed", [service, key]) => (service, Some(key)),
        _ => return Err("unsupported native DI dependency declaration".into()),
    };
    let shared = Type::Own(SHARED.to_owned(), vec![service.clone()]);
    let result = Type::Own(DI_DEPENDENCY.to_owned(), vec![shared.clone()]);
    if input != &shared
        || types.of(expr) != Some(&Type::Static(DI_DEPENDENCIES.to_owned(), vec![]))
        || method.owner.as_deref() != Some(DI_DEPENDENCIES)
        || method.owner_arity != 0
        || method.name != name.text
        || method.overload != 0
        || method.generics != method.type_args.len()
        || method.extension
        || method.rest_from.is_some()
        || !method.params.is_empty()
        || !args.is_empty()
        || method.ret
            != Type::Own(
                DI_DEPENDENCY.to_owned(),
                vec![Type::Own(
                    SHARED.to_owned(),
                    vec![Type::Param("T".to_owned())],
                )],
            )
        || types.of(&arg.value) != Some(&result)
        || types.conversion(&arg.value).is_some()
        || types.recast(&arg.value).is_some()
        || written.len() != method.type_args.len()
        || !written
            .iter()
            .zip(&method.type_args)
            .all(|(written, ty)| input_type(written, ty))
    {
        return Err("native DI requires the exact bundled dependency type".into());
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

fn lifetime_value<'a>(expression: &'a Expr, types: &Types) -> Result<&'a str> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &expression.kind
    else {
        return Err("native DI requires a bundled Lifetime member".into());
    };
    if types.of(expr) != Some(&Type::Static(DI_LIFETIME.to_owned(), vec![]))
        || types.of(expression) != Some(&Type::own(DI_LIFETIME))
        || !matches!(name.text.as_str(), "Transient" | "Scoped" | "Singleton")
    {
        return Err("native DI requires a bundled Lifetime member".into());
    }
    Ok(&name.text)
}

fn factory_value(
    factory: &Arg,
    service: &Type,
    input: Option<&Type>,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<(String, String)> {
    let ExprKind::Lambda {
        params,
        body: LambdaBody::Expr(value),
        asynchronous: false,
    } = &factory.value.kind
    else {
        return Err("native DI currently requires an expression factory".into());
    };
    let shared = Type::Own(SHARED.to_owned(), vec![service.clone()]);
    let expected = Type::Fn(
        input.into_iter().cloned().collect(),
        Box::new(shared.clone()),
    );
    if types.of(&factory.value) != Some(&expected) {
        return Err("native DI requires an exact typed Shared factory".into());
    }
    let mut factory_scope = scope.clone();
    factory_scope.instance_receiver = false;
    let binding = match (input, params.as_slice()) {
        (None, []) => "()".to_owned(),
        (Some(input), [param]) if param.ty.as_ref().is_none_or(|ty| input_type(ty, input)) => {
            factory_scope.host_di_owned_locals.insert(&param.name.text);
            emit::ident("v", &param.name.text)?
        }
        _ => return Err("native DI requires the declared factory input".into()),
    };
    let ExprKind::New {
        ty: Some(declared),
        args: Some(args),
        init,
        items,
    } = &value.kind
    else {
        return Err("native DI requires a fresh Shared value".into());
    };
    let [arg] = args.as_slice() else {
        return Err("native DI Shared requires exactly one value".into());
    };
    if !shared_item(declared)
        .is_some_and(|item| authored_name(service).is_ok_and(|name| named_type(item, name)))
        || types.of(value) != Some(&shared)
        || !init.is_empty()
        || !items.is_empty()
        || arg.name.is_some()
        || arg.pass.is_some()
        || types.of(&arg.value) != Some(service)
    {
        return Err("native DI requires the exact concrete Shared service value".into());
    }
    Ok((
        binding,
        emit::expression(&arg.value, types, &factory_scope)?,
    ))
}
