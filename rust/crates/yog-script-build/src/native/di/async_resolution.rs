//! An async resolution retains an owned Scope lease in the compiled frame.
//! The existing yog-di graph owns activation/cache and the existing runtime
//! owns the result task. No borrowed host scope escapes into a 'static frame.
use yog_script_analyze::{
    Type, Types,
    ast::{Decl, Expr, ExprKind, Method, Modifier, TypeKind, UnOp},
};
use yog_script_ids::{
    members::VALUE,
    system::{DI_SCOPE, SHARED, TASK},
};

use super::{
    Resolution, ResolutionKind, Result, authored_name, emit, named_type, native_type,
    returned_expression, shared_item,
};

pub(super) fn render(
    declaration: &Decl,
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
    visibility: &str,
) -> Result<Option<String>> {
    if !declaration.has(Modifier::Async) {
        return Ok(None);
    }
    let [parameter] = method.params.as_slice() else {
        return Ok(None);
    };
    if !shared_item(&parameter.ty).is_some_and(|item| named_type(item, DI_SCOPE)) {
        return Ok(None);
    }
    validate_signature(declaration, method, types, scope)?;
    let awaited = returned_expression(method)?;
    let ExprKind::Unary {
        op: UnOp::Await,
        expr: call,
    } = &awaited.kind
    else {
        return Err("native async DI must directly await Scope resolution".into());
    };
    let (plan, receiver) = Resolution::checked_operation(call, types, ResolutionKind::Async)?;
    validate_receiver(receiver, types, &parameter.name.text)?;
    validate_return(method, &plan)?;
    if types.of(awaited) != Some(&Type::Own(SHARED.to_owned(), vec![plan.service.clone()]))
        || types.conversion(awaited).is_some()
        || types.recast(awaited).is_some()
    {
        return Err("native async DI cannot erase a conversion of the awaited service".into());
    }
    let service = native_type(plan.service, scope)?;
    let lookup = plan.lookup(scope, ResolutionKind::Async)?;
    let name = emit::ident("ys", &method.name.text)?;
    let lease = emit::ident("v", &parameter.name.text)?;
    Ok(Some(format!(
        "{visibility}fn {name}({lease}: ::yog_di::Arc<::yog_di::Scope>) -> ::yog_script_runtime::Task<{service}> {{\n::yog_script_runtime::Task::start_shared(async move {{\nlet resolved = {lease}.{lookup}.await.map_err(|error| ::yog_script_runtime::TaskError::fault(error.to_string()));\n::std::mem::drop({lease});\nresolved\n}})\n}}\n"
    )))
}

fn validate_signature(
    declaration: &Decl,
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Result<()> {
    let parameter = &method.params[0];
    if !scope.classes.is_some_and(|classes| classes.pending_tasks)
        || !types.library_di_scope()
        || !types.library_tasks()
        || !declaration.has(Modifier::Static)
        || declaration.modifiers.iter().any(|m| {
            !matches!(
                m,
                Modifier::Public | Modifier::Private | Modifier::Static | Modifier::Async
            )
        })
        || !declaration.attributes.is_empty()
        || !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.explicit.is_some()
        || method.requires.is_some()
        || parameter.pass.is_some()
        || parameter.params
        || parameter.extension
        || parameter.lifetime.is_some()
        || parameter.default.is_some()
    {
        return Err(
            "native async DI requires an owned Shared<Scope> and runtime-backed lowering".into(),
        );
    }
    Ok(())
}

fn validate_receiver(receiver: &Expr, types: &Types, parameter: &str) -> Result<()> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &receiver.kind
    else {
        return Err("native async DI requires the owned scope lease's Value".into());
    };
    if name.text != VALUE
        || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == parameter)
        || !types.is_local(expr)
        || types.of(expr) != Some(&Type::Own(SHARED.to_owned(), vec![Type::own(DI_SCOPE)]))
        || types.conversion(expr).is_some()
        || types.recast(expr).is_some()
        || types.conversion(receiver).is_some()
        || types.recast(receiver).is_some()
    {
        return Err("native async DI must use the exact bundled scope lease".into());
    }
    Ok(())
}

fn validate_return(method: &Method, plan: &Resolution<'_>) -> Result<()> {
    let item = authored_name(plan.service)?;
    if !method.ret.as_ref().is_some_and(|ret| {
        matches!(&ret.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == TASK
            && matches!(args.as_slice(), [ty] if shared_item(ty).is_some_and(|service| named_type(service, item))))
    }) {
        return Err("native async DI requires the exact Task<Shared<T>> return".into());
    }
    Ok(())
}
