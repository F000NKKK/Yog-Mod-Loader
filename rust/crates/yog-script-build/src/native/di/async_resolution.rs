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
    Resolution, ResolutionKind, Result, authored_name, emit, named_type, native_type, optional,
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
    let item = task_item(method).ok_or("native async DI requires an explicit Task return")?;
    let (kind, written) = if let Some(item) = optional::written_item(item) {
        (ResolutionKind::OptionalAsync, item)
    } else {
        (
            ResolutionKind::Async,
            shared_item(item).ok_or("native async DI requires Shared<T> or Shared<T>?")?,
        )
    };
    let plan = checked_await(
        returned_expression(method)?,
        types,
        &parameter.name.text,
        kind,
    )?;
    if !named_type(written, authored_name(plan.service)?) {
        return Err("native async DI requires the exact declared Task result".into());
    }
    render_adapter(method, scope, visibility, &plan, kind).map(Some)
}

fn render_adapter(
    method: &Method,
    scope: &emit::Scope<'_>,
    visibility: &str,
    plan: &Resolution<'_>,
    kind: ResolutionKind,
) -> Result<String> {
    let service = native_type(plan.service, scope)?;
    let (result, start) = match kind {
        ResolutionKind::OptionalAsync => (format!("Option<::yog_di::Arc<{service}>>"), "start"),
        _ => (service, "start_shared"),
    };
    let lookup = plan.lookup(scope, kind)?;
    let name = emit::ident("ys", &method.name.text)?;
    let lease = emit::ident("v", &method.params[0].name.text)?;
    Ok(format!(
        "{visibility}fn {name}({lease}: ::yog_di::Arc<::yog_di::Scope>) -> ::yog_script_runtime::Task<{result}> {{\n::yog_script_runtime::Task::{start}(async move {{\nlet resolved = {lease}.{lookup}.await.map_err(|error| ::yog_script_runtime::TaskError::fault(error.to_string()));\n::std::mem::drop({lease});\nresolved\n}})\n}}\n"
    ))
}

fn checked_await<'a>(
    awaited: &Expr,
    types: &'a Types,
    parameter: &str,
    kind: ResolutionKind,
) -> Result<Resolution<'a>> {
    let ExprKind::Unary {
        op: UnOp::Await,
        expr: call,
    } = &awaited.kind
    else {
        return Err("native async DI must directly await Scope resolution".into());
    };
    let (plan, receiver) = Resolution::checked_operation(call, types, kind)?;
    validate_receiver(receiver, types, parameter)?;
    let expected = match kind {
        ResolutionKind::OptionalAsync => ResolutionKind::Optional,
        _ => ResolutionKind::Sync,
    }
    .result_type(plan.service);
    if types.of(awaited) != Some(&expected)
        || types.conversion(awaited).is_some()
        || types.recast(awaited).is_some()
    {
        return Err("native async DI cannot erase a conversion of the awaited service".into());
    }
    Ok(plan)
}

fn task_item(method: &Method) -> Option<&yog_script_analyze::ast::Type> {
    let ret = method.ret.as_ref()?;
    let TypeKind::Path { path, args } = &ret.kind else {
        return None;
    };
    match (path.as_slice(), args.as_slice()) {
        ([name], [item]) if name.text == TASK => Some(item),
        _ => None,
    }
}

fn scalar_task(method: &Method) -> Option<String> {
    super::scalar_decl(task_item(method)?).ok()
}

/// A scalar consumer keeps its checked Shared handles in one frame,
/// including optional results and early null exits. The scope lease is
/// released on every terminal path.
fn scalar_consumer<'a>(
    method: &'a Method,
    types: &'a Types,
    scope: &emit::Scope<'a>,
    visibility: &str,
    result: String,
) -> Result<String> {
    let parameter = &method.params[0].name.text;
    let lease = emit::ident("v", parameter)?;
    let name = emit::ident("ys", &method.name.text)?;
    let Some(MethodBody::Block(block)) = method.body.as_ref() else {
        return Err("native async DI scalar consumer requires checked local resolutions".into());
    };
    let Some((Stmt::Return(Some(returned), _), prefix)) = block.stmts.split_last() else {
        return Err("native async DI scalar consumer needs one final scalar return".into());
    };
    let mut frame = ScalarFrame {
        types,
        scope: scope.clone(),
        parameter,
        lease,
        result,
        code: String::new(),
    };
    for stmt in prefix {
        frame.statement(stmt)?;
    }
    if frame.scope.host_di_owned_locals.is_empty() && frame.scope.host_di_optional_locals.is_empty()
    {
        return Err("native async DI scalar consumer needs at least one resolution".into());
    }
    let value = frame.scalar(returned)?;
    crate::native::source_map::mark(&mut frame.code, returned.span);
    frame.code.push_str(&format!("Ok({value})\n"));
    let ScalarFrame {
        lease,
        result,
        code,
        ..
    } = frame;
    Ok(format!(
        "{visibility}fn {name}({lease}: ::yog_di::Arc<::yog_di::Scope>) -> ::yog_script_runtime::Task<{result}> {{\n::yog_script_runtime::Task::start(async move {{\nlet resolved = async {{\n{code}}}.await;\n::std::mem::drop({lease});\nresolved\n}})\n}}\n"
    ))
}

struct ScalarFrame<'a> {
    types: &'a Types,
    scope: emit::Scope<'a>,
    parameter: &'a str,
    lease: String,
    result: String,
    code: String,
}

impl<'a> ScalarFrame<'a> {
    fn statement(&mut self, stmt: &'a Stmt) -> Result<()> {
        match stmt {
            Stmt::Local {ty: declared, binding: Binding::One(binding), value: Some(value), mutable: false} =>
                self.resolution(binding, declared.as_ref(), value),
            Stmt::If {cond, then, otherwise: None} => self.null_exit(cond, then),
            _ => Err("native async DI scalar consumer requires immutable awaited Shared locals or checked null exits".into()),
        }
    }

    fn resolution(
        &mut self,
        binding: &'a yog_script_analyze::ast::Name,
        declared: Option<&yog_script_analyze::ast::Type>,
        value: &Expr,
    ) -> Result<()> {
        let optional = self.types.of(value).and_then(optional::service).is_some();
        let kind = if optional {
            ResolutionKind::OptionalAsync
        } else {
            ResolutionKind::Async
        };
        let plan = checked_await(value, self.types, self.parameter, kind)?;
        if binding.text == self.parameter
            || self
                .scope
                .host_di_owned_locals
                .contains(binding.text.as_str())
            || self.scope.host_di_optional_locals.contains(&binding.text)
            || declared.is_some_and(|ty| {
                let item = if optional {
                    optional::written_item(ty)
                } else {
                    shared_item(ty)
                };
                !item.is_some_and(|item| {
                    authored_name(plan.service).is_ok_and(|name| named_type(item, name))
                })
            })
        {
            return Err(
                "native async DI scalar consumer requires exact distinct Shared locals".into(),
            );
        }
        let lookup = plan.lookup(&self.scope, kind)?;
        let variable = emit::ident("v", &binding.text)?;
        if optional {
            self.scope
                .host_di_optional_locals
                .insert(binding.text.clone());
        } else {
            self.scope
                .host_di_owned_locals
                .insert(binding.text.as_str());
        }
        crate::native::source_map::mark(&mut self.code, binding.span);
        self.code.push_str(&format!("let {variable} = {}.{lookup}.await.map_err(|error| ::yog_script_runtime::TaskError::fault(error.to_string()))?;\n", self.lease));
        Ok(())
    }

    fn null_exit(&mut self, cond: &Expr, then: &Stmt) -> Result<()> {
        let condition = optional::null_test(cond, self.types, &self.scope)
            .ok_or("native async DI early exit requires a checked optional Shared null test")??;
        let returned = match then {
            Stmt::Return(Some(value), _) => value,
            Stmt::Block(block) => match block.stmts.as_slice() {
                [Stmt::Return(Some(value), _)] => value,
                _ => return Err("native async DI null exit requires a single scalar return".into()),
            },
            _ => return Err("native async DI null exit requires a scalar return".into()),
        };
        let value = self.scalar(returned)?;
        crate::native::source_map::mark(&mut self.code, cond.span);
        self.code
            .push_str(&format!("if {condition} {{ return Ok({value}); }}\n"));
        Ok(())
    }

    fn scalar(&self, returned: &Expr) -> Result<String> {
        if self
            .types
            .of(returned)
            .and_then(|ty| emit::local_scalar(ty).ok())
            != Some(self.result.as_str())
        {
            return Err("native async DI scalar consumer requires the exact scalar result".into());
        }
        emit::expression(returned, self.types, &self.scope)
    }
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
