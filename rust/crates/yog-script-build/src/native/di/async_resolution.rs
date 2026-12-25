//! An async resolution retains an owned Scope lease in the compiled frame.
//! The existing yog-di graph owns activation/cache and the existing runtime
//! owns the result task. No borrowed host scope escapes into a 'static frame.
use yog_script_analyze::{
    Type, Types,
    ast::{Binding, Decl, Expr, ExprKind, Method, MethodBody, Modifier, Stmt, TypeKind, UnOp},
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
    if let Some(result) = scalar_task(method) {
        return scalar_consumer(method, types, scope, visibility, result).map(Some);
    }
    let awaited = returned_expression(method)?;
    let plan = checked_await(awaited, types, &parameter.name.text)?;
    validate_return(method, &plan)?;
    let service = native_type(plan.service, scope)?;
    let lookup = plan.lookup(scope, ResolutionKind::Async)?;
    let name = emit::ident("ys", &method.name.text)?;
    let lease = emit::ident("v", &parameter.name.text)?;
    Ok(Some(format!(
        "{visibility}fn {name}({lease}: ::yog_di::Arc<::yog_di::Scope>) -> ::yog_script_runtime::Task<{service}> {{\n::yog_script_runtime::Task::start_shared(async move {{\nlet resolved = {lease}.{lookup}.await.map_err(|error| ::yog_script_runtime::TaskError::fault(error.to_string()));\n::std::mem::drop({lease});\nresolved\n}})\n}}\n"
    )))
}

fn checked_await<'a>(awaited: &Expr, types: &'a Types, parameter: &str) -> Result<Resolution<'a>> {
    let ExprKind::Unary {
        op: UnOp::Await,
        expr: call,
    } = &awaited.kind
    else {
        return Err("native async DI must directly await Scope resolution".into());
    };
    let (plan, receiver) = Resolution::checked_operation(call, types, ResolutionKind::Async)?;
    validate_receiver(receiver, types, parameter)?;
    if types.of(awaited) != Some(&Type::Own(SHARED.to_owned(), vec![plan.service.clone()]))
        || types.conversion(awaited).is_some()
        || types.recast(awaited).is_some()
    {
        return Err("native async DI cannot erase a conversion of the awaited service".into());
    }
    Ok(plan)
}

fn scalar_task(method: &Method) -> Option<String> {
    let ret = method.ret.as_ref()?;
    let TypeKind::Path { path, args } = &ret.kind else {
        return None;
    };
    if path.len() != 1 || path[0].text != TASK {
        return None;
    }
    let [item] = args.as_slice() else { return None };
    super::scalar_decl(item).ok()
}

/// Lower a straight-line consumer of owned Shared<T> results over successive
/// suspension points. All lookups await the same scope; the final expression
/// uses the checked native scalar emitter.
fn scalar_consumer(
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
    visibility: &str,
    result: String,
) -> Result<String> {
    let parameter = &method.params[0].name.text;
    let lease = emit::ident("v", parameter)?;
    let name = emit::ident("ys", &method.name.text)?;
    let Some(MethodBody::Block(block)) = method.body.as_ref() else {
        return Err("native async DI scalar consumer requires checked local resolutions".into());
    };
    let Some((Stmt::Return(Some(returned), _), locals)) = block.stmts.split_last() else {
        return Err("native async DI scalar consumer needs one final scalar return".into());
    };
    if locals.is_empty() {
        return Err("native async DI scalar consumer needs at least one resolution".into());
    }
    let mut scalar_scope = scope.clone();
    let mut code = String::new();
    for local in locals {
        let Stmt::Local {
            ty: declared,
            binding: Binding::One(binding),
            value: Some(value),
            mutable: false,
        } = local
        else {
            return Err(
                "native async DI scalar consumer requires immutable awaited Shared locals".into(),
            );
        };
        let plan = checked_await(value, types, parameter)?;
        if binding.text == *parameter
            || !scalar_scope
                .host_di_owned_locals
                .insert(binding.text.as_str())
            || declared.as_ref().is_some_and(|ty| {
                !shared_item(ty).is_some_and(|item| {
                    authored_name(plan.service).is_ok_and(|name| named_type(item, name))
                })
            })
        {
            return Err(
                "native async DI scalar consumer requires exact distinct Shared locals".into(),
            );
        }
        let lookup = plan.lookup(scope, ResolutionKind::Async)?;
        let variable = emit::ident("v", &binding.text)?;
        crate::native::source_map::mark(&mut code, binding.span);
        code.push_str(&format!("let {variable} = {lease}.{lookup}.await.map_err(|error| ::yog_script_runtime::TaskError::fault(error.to_string()))?;\n"));
    }
    if types
        .of(returned)
        .and_then(|ty| emit::local_scalar(ty).ok())
        != Some(result.as_str())
    {
        return Err("native async DI scalar consumer requires the exact scalar result".into());
    }
    let value = emit::expression(returned, types, &scalar_scope)?;
    crate::native::source_map::mark(&mut code, returned.span);
    code.push_str(&format!("Ok({value})\n"));
    Ok(format!(
        "{visibility}fn {name}({lease}: ::yog_di::Arc<::yog_di::Scope>) -> ::yog_script_runtime::Task<{result}> {{\n::yog_script_runtime::Task::start(async move {{\nlet resolved = async {{\n{code}}}.await;\n::std::mem::drop({lease});\nresolved\n}})\n}}\n"
    ))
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
