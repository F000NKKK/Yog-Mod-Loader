//! Eager native lowering for the provably non-throwing, already-ready Task
//! subset, and opt-in pending Task input continuations. Runtime-backed
//! state machines observe a shared task, not a single-consumption future.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use yog_script_analyze::{
    Type, Types,
    ast::{
        BinOp, Binding, Decl, Expr, ExprKind, Method, MethodBody, Modifier, Stmt, TypeKind, UnOp,
    },
};
use yog_script_ids::{members::FROM_RESULT, system::TASK};

mod calls;
mod cancellation;
mod channel;
mod completion;
mod control_flow;
mod copy_value;
mod countdown;
mod delay;
mod join;
mod pool;
mod semaphore;
mod signal;
mod yield_task;
use join::Materialized;

use super::{Result, emit};

/// Shared exactly once per output, not once per authored file. The result is
/// borrowed so a completed task can be awaited repeatedly without reexecution.
pub(super) const PRELUDE: &str = r#"
/// An eager, proven-successful Yog Script task. No shared completion is needed.
#[derive(Clone, Debug)]
pub struct YogTask<T> { value: T }
impl<T: Copy> YogTask<T> {
    fn ready(value: T) -> Self { Self { value } }
    pub fn result(&self) -> T { self.value }
    pub fn is_completed(&self) -> bool { true }
    pub fn is_completed_successfully(&self) -> bool { true }
    pub fn is_faulted(&self) -> bool { false }
    pub fn is_cancelled(&self) -> bool { false }
}
"#;

/// Requirements are derived from checked operations, never generated text.
#[derive(Default)]
pub(super) struct Requirements {
    pub ready: bool,
    pub runtime: bool,
    pub timers: bool,
}

impl Requirements {
    pub fn merge(&mut self, other: Self) {
        self.ready |= other.ready;
        self.runtime |= other.runtime;
        self.timers |= other.timers;
    }

    pub fn scheduler_plan(&self) -> String {
        let drivers = if self.timers { "Timers" } else { "Compute" };
        format!(
            "pub const fn yog_scheduler_plan(workers: ::std::num::NonZeroUsize) -> ::yog_script_runtime::SchedulerPlan {{\n    ::yog_script_runtime::SchedulerPlan::new(workers, ::yog_script_runtime::DriverPlan::{drivers})\n}}\n"
        )
    }
}

pub(super) fn render(
    declaration: &Decl,
    method: &Method,
    types: &Types,
    scope: &emit::Scope<'_>,
    visibility: &str,
    allow_pending: bool,
) -> Result<(String, Requirements)> {
    validate_signature(declaration, method, types)?;
    let scalar = result_value(method, scope)?;
    let mut body = ReadyBody {
        types,
        scope,
        result_value: &scalar,
        locals: BTreeSet::new(),
        mutable_values: BTreeSet::new(),
        nullable_channel_locals: BTreeMap::new(),
        tasks: BTreeSet::new(),
        pending_inputs: BTreeSet::new(),
        materialized_tasks: BTreeSet::new(),
        joined_arrays: BTreeSet::new(),
        cancellation_tokens: BTreeSet::new(),
        cancellation_sources: BTreeSet::new(),
        completion_sources: BTreeSet::new(),
        completion_errors: BTreeSet::new(),
        message_inputs: BTreeSet::new(),
        delay_inputs: BTreeMap::new(),
        channel_bindings: BTreeMap::new(),
        semaphores: BTreeSet::new(),
        signals: BTreeSet::new(),
        countdowns: BTreeSet::new(),
        suspends: Cell::new(false),
        checks_failure: false,
        early_return: false,
        uses_ready: Cell::new(false),
        runtime_linked: allow_pending,
        timers: false,
    };
    let mut params = body.parameters(method, allow_pending)?;
    if scope.instance_receiver {
        params = if params.is_empty() {
            "&self".into()
        } else {
            format!("&self, {params}")
        };
    }
    let method_body = method
        .body
        .as_ref()
        .ok_or("native ready task requires a body")?;
    let code = body.method_body(method_body)?;
    let name = emit::ident("ys", &method.name.text)?;
    let pending = body.requires_frame();
    if pending && scope.instance_receiver {
        return Err("native pending task requires a static method until owned receiver frames are supported".into());
    }
    let requirements = Requirements {
        ready: (!pending && !allow_pending) || body.uses_ready.get(),
        runtime: allow_pending,
        timers: body.timers,
    };
    if !pending && body.checks_failure {
        // The entire checked body is synchronous. Preserve eager failure
        // without allocating a pinned future or entering a worker runtime.
        Ok((
            format!(
                "{visibility}fn {name}({params}) -> ::yog_script_runtime::Task<{scalar}> {{\nmatch (|| -> Result<{scalar}, ::yog_script_runtime::TaskError> {{\n{code}}})() {{\nOk(value) => ::yog_script_runtime::Task::from_result(value),\nErr(error) => ::yog_script_runtime::Task::from_error(error),\n}}\n}}\n"
            ),
            requirements,
        ))
    } else if !pending {
        let result = if allow_pending {
            "::yog_script_runtime::Task"
        } else {
            "YogTask"
        };
        Ok((
            format!("{visibility}fn {name}({params}) -> {result}<{scalar}> {{\n{code}}}\n"),
            requirements,
        ))
    } else {
        Ok((
            format!(
                "{visibility}fn {name}({params}) -> ::yog_script_runtime::Task<{scalar}> {{\n::yog_script_runtime::Task::start(async move {{\n{code}}})\n}}\n"
            ),
            requirements,
        ))
    }
}

fn validate_signature(declaration: &Decl, method: &Method, types: &Types) -> Result<()> {
    if !types.library_tasks()
        || !(declaration.has(Modifier::Static) || declaration.has(Modifier::Readonly))
        || !declaration.attributes.is_empty()
        || declaration.modifiers.iter().any(|m| {
            !matches!(
                m,
                Modifier::Public
                    | Modifier::Private
                    | Modifier::Static
                    | Modifier::Async
                    | Modifier::Readonly
            )
        })
        || method.explicit.is_some()
        || !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.requires.is_some()
    {
        return Err(
            "native ready task requires an unshadowed library Task and a static or readonly instance method".into(),
        );
    }
    Ok(())
}

fn result_value(method: &Method, scope: &emit::Scope<'_>) -> Result<String> {
    let ret = method
        .ret
        .as_ref()
        .ok_or("native ready task requires Task<T>")?;
    let TypeKind::Path { path, args } = &ret.kind else {
        return Err("native ready task requires Task<T>".into());
    };
    if path.len() != 1 || path[0].text != TASK {
        return Err("native ready task requires Task or Task<T>".into());
    }
    if args.is_empty() {
        return Ok("()".into());
    }
    let [item] = args.as_slice() else {
        return Err("native ready task requires one copy value".into());
    };
    copy_value::declaration(scope, item)
}

/// Only ordinary, owned copy-valued Task parameters may enter the experimental
/// shared runtime ABI; no references or arbitrary generic values escape.
fn copy_task_input(
    scope: &emit::Scope<'_>,
    ty: &yog_script_analyze::ast::Type,
) -> Result<Option<String>> {
    let TypeKind::Path { path, args } = &ty.kind else {
        return Ok(None);
    };
    if path.len() != 1 || path[0].text != TASK {
        return Ok(None);
    }
    if args.is_empty() {
        return Ok(Some("()".into()));
    }
    let [item] = args.as_slice() else {
        return Err("native pending task requires Task<T> input".into());
    };
    copy_value::declaration(scope, item).map(Some)
}

struct ReadyBody<'a> {
    types: &'a Types,
    scope: &'a emit::Scope<'a>,
    result_value: &'a str,
    locals: BTreeSet<String>,
    mutable_values: BTreeSet<String>,
    nullable_channel_locals: BTreeMap<String, Type>,
    tasks: BTreeSet<String>,
    pending_inputs: BTreeSet<String>,
    materialized_tasks: BTreeSet<String>,
    joined_arrays: BTreeSet<String>,
    cancellation_tokens: BTreeSet<String>,
    cancellation_sources: BTreeSet<String>,
    completion_sources: BTreeSet<String>,
    completion_errors: BTreeSet<String>,
    message_inputs: BTreeSet<String>,
    delay_inputs: BTreeMap<String, delay::DelayInput>,
    channel_bindings: BTreeMap<String, channel::Binding>,
    semaphores: BTreeSet<String>,
    signals: BTreeSet<String>,
    countdowns: BTreeSet<String>,
    suspends: Cell<bool>,
    checks_failure: bool,
    early_return: bool,
    uses_ready: Cell<bool>,
    runtime_linked: bool,
    timers: bool,
}

impl ReadyBody<'_> {
    fn requires_frame(&self) -> bool {
        !self.pending_inputs.is_empty() || self.suspends.get()
    }

    fn returns_outcome(&self) -> bool {
        self.checks_failure || self.requires_frame()
    }

    fn statement(&mut self, statement: &Stmt, code: &mut String) -> Result<()> {
        if matches!(statement, Stmt::Return(None, _)) {
            return self.void_return(code, false);
        }
        if self.scalar_control(statement, code)?
            || self.channel_foreach(statement, code)?
            || self.value_assignment(statement, code)?
        {
            return Ok(());
        }
        if let Stmt::Expr(value) = statement {
            if self.await_statement(value, code)? {
                return Ok(());
            }
            if let Some(task) = self.pool_task(value)? {
                let _ = writeln!(code, "let _ = {task};");
                return Ok(());
            }
        }
        if self.channel_statement(statement, code)?
            || self.cancellation_statement(statement, code)?
            || self.completion_statement(statement, code)?
            || self.semaphore_statement(statement, code)?
            || self.signal_statement(statement, code)?
            || self.countdown_statement(statement, code)?
        {
            return Ok(());
        }
        self.local(statement, code)
    }

    fn await_statement(&mut self, value: &Expr, code: &mut String) -> Result<bool> {
        if let Expr {
            kind:
                ExprKind::Unary {
                    op: UnOp::Await,
                    expr,
                },
            ..
        } = value
        {
            if let Some(operation) = self.channel_await(expr, channel::AwaitKind::Statement)? {
                let _ = writeln!(code, "{operation};");
                return Ok(true);
            }
            if let Some(operation) = self.semaphore_await(expr)? {
                self.suspends.set(true);
                let _ = writeln!(code, "{operation};");
                return Ok(true);
            }
            if let Some(operation) = self.signal_await(expr)? {
                self.suspends.set(true);
                let _ = writeln!(code, "{operation};");
                return Ok(true);
            }
            if let Some(operation) = self.countdown_await(expr)? {
                self.suspends.set(true);
                let _ = writeln!(code, "{operation};");
                return Ok(true);
            }
            if let Some((task, _)) = self.materialized_task(expr)? {
                self.suspends.set(true);
                let _ = writeln!(code, "{task}.observe_completion().await?;");
                return Ok(true);
            }
            if self.yield_operation(expr)? {
                self.suspends.set(true);
                let _ = writeln!(
                    code,
                    "::yog_script_runtime::Task::<()>::await_yield().await?;"
                );
                return Ok(true);
            }
            if let Some(ready) = self.ready_discard(expr)? {
                let _ = writeln!(code, "let _ = ({ready}).result();");
                return Ok(true);
            }
            let plan = self.delay_plan(expr)?;
            self.timers = true;
            self.suspends.set(true);
            let _ = writeln!(code, "{}", plan.render());
            return Ok(true);
        }
        Ok(false)
    }

    fn parameters(&mut self, method: &Method, allow_pending: bool) -> Result<String> {
        method
            .params
            .iter()
            .map(|p| {
                if p.extension
                    || p.params
                    || p.pass.is_some()
                    || p.lifetime.is_some()
                    || p.default.is_some()
                {
                    return Err("native ready tasks only take ordinary value parameters".into());
                }
                if let Some(scalar) = copy_task_input(self.scope, &p.ty)? {
                    if !allow_pending {
                        return Err("native pending Task inputs require runtime-backed lowering".into());
                    }
                    self.pending_inputs.insert(p.name.text.clone());
                    return Ok(format!(
                        "{}: ::yog_script_runtime::Task<{scalar}>",
                        emit::ident("v", &p.name.text)?
                    ));
                }
                if let Some(endpoint) = channel::Binding::from_source(self.scope, &p.ty)? {
                    if !self.runtime_linked || !endpoint.bundled(self.types) {
                        return Err("native channel endpoints require bundled channels and runtime-backed lowering".into());
                    }
                    let rust_type = endpoint.rust_type();
                    self.channel_bindings.insert(p.name.text.clone(), endpoint);
                    return Ok(format!("{}: {rust_type}", emit::ident("v", &p.name.text)?));
                }
                if cancellation::is_token_type(&p.ty) {
                    if !self.runtime_linked || !self.types.library_cancellation_token() {
                        return Err("native CancellationToken requires the bundled token and runtime-backed lowering".into());
                    }
                    self.cancellation_tokens.insert(p.name.text.clone());
                    return Ok(format!(
                        "{}: ::yog_script_runtime::CancellationToken",
                        emit::ident("v", &p.name.text)?
                    ));
                }
                if semaphore::is_type(&p.ty) {
                    if !self.runtime_linked || !self.types.library_semaphore() {
                        return Err("native Semaphore requires bundled type and runtime-backed lowering".into());
                    }
                    self.semaphores.insert(p.name.text.clone());
                    self.checks_failure = true;
                    return Ok(format!("{}: ::yog_script_runtime::Semaphore", emit::ident("v", &p.name.text)?));
                }
                if signal::is_type(&p.ty) {
                    if !self.runtime_linked || !self.types.library_signal() {
                        return Err("native Signal requires bundled type and runtime-backed lowering".into());
                    }
                    self.signals.insert(p.name.text.clone());
                    self.checks_failure = true;
                    return Ok(format!("{}: ::yog_script_runtime::Signal", emit::ident("v", &p.name.text)?));
                }
                if countdown::is_type(&p.ty) {
                    if !self.runtime_linked || !self.types.library_countdown() {
                        return Err("native Countdown requires bundled type and runtime-backed lowering".into());
                    }
                    self.countdowns.insert(p.name.text.clone());
                    self.checks_failure = true;
                    return Ok(format!("{}: ::yog_script_runtime::Countdown", emit::ident("v", &p.name.text)?));
                }
                if let Some(input) = delay::DelayInput::from_source(&p.ty) {
                    if !self.runtime_linked || !input.bundled(self.types) {
                        return Err("native dynamic delay requires the bundled duration and runtime-backed lowering".into());
                    }
                    self.delay_inputs.insert(p.name.text.clone(), input);
                    return Ok(format!("{}: {}", emit::ident("v", &p.name.text)?, input.rust_type()));
                }
                if matches!(&p.ty.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == "string" && args.is_empty()) {
                    if !self.runtime_linked || !self.types.library_error() {
                        return Err("native fault messages require runtime-linked generation and bundled Error".into());
                    }
                    self.message_inputs.insert(p.name.text.clone());
                    return Ok(format!("{}: ::std::string::String", emit::ident("v", &p.name.text)?));
                }
                let ty = copy_value::declaration(self.scope, &p.ty)?;
                self.locals.insert(p.name.text.clone());
                Ok(format!("{}: {ty}", emit::ident("v", &p.name.text)?))
            })
            .collect::<Result<Vec<_>>>()
            .map(|parts| parts.join(", "))
    }

    fn method_body(&mut self, body: &MethodBody) -> Result<String> {
        let mut code = String::new();
        let mut value = if self.result_value == "()" {
            let mut terminal_return = false;
            match body {
                MethodBody::Block(block) => {
                    for (i, statement) in block.stmts.iter().enumerate() {
                        let last = i + 1 == block.stmts.len();
                        if last && matches!(statement, Stmt::Return(None, _)) {
                            break;
                        }
                        self.statement(statement, &mut code)?;
                        terminal_return = last && control_flow::returns_on_all_paths(statement);
                    }
                }
                MethodBody::Expr(value) => {
                    if !self.await_statement(value, &mut code)? {
                        return Err("native void async expression body requires an await".into());
                    }
                }
            }
            if terminal_return {
                String::new()
            } else {
                "()".to_owned()
            }
        } else {
            let value = match body {
                MethodBody::Expr(value) => Some(value),
                MethodBody::Block(block) => {
                    let (last, prefix) = block
                        .stmts
                        .split_last()
                        .ok_or("native ready task needs a return")?;
                    for statement in prefix {
                        self.statement(statement, &mut code)?;
                    }
                    match last {
                        Stmt::Return(Some(value), _) => Some(value),
                        terminal if control_flow::returns_on_all_paths(terminal) => {
                            self.statement(terminal, &mut code)?;
                            None
                        }
                        _ => return Err("native ready task must end with a value return".into()),
                    }
                }
            };
            value
                .map(|value| self.return_value(value))
                .transpose()?
                .unwrap_or_default()
        };
        // All branch returns have the same checked value result. Emit the
        // result wrapper only after scanning every possible suspension and
        // failure path, not according to whichever branch was visited first.
        if self.early_return {
            code = format!("let ys_result = 'ys_result: {{\n{code}{value}\n}};\n");
            value = "ys_result".into();
        }
        if !self.returns_outcome() {
            let constructor = if self.runtime_linked {
                "::yog_script_runtime::Task::from_result"
            } else {
                "YogTask::ready"
            };
            let _ = writeln!(code, "{constructor}({value})");
        } else {
            let _ = writeln!(code, "Ok({value})");
        }
        Ok(code)
    }

    fn void_return(&mut self, code: &mut String, channel: bool) -> Result<()> {
        if self.result_value != "()" {
            return Err("native Task<T> requires an exact return value".into());
        }
        if channel {
            code.push_str("return Ok(());\n");
        } else {
            self.early_return = true;
            code.push_str("break 'ys_result ();\n");
        }
        Ok(())
    }

    /// Exact result type at every return site; awaiting the result can
    /// itself suspend or propagate a fault/cancellation in the same frame.
    fn return_value(&self, value: &Expr) -> Result<String> {
        if self.value_type(self.checked(value)?)? != self.result_value {
            return Err("native ready task return must keep the exact checked value type".into());
        }
        self.copy_expression(value)
    }

    fn local(&mut self, statement: &Stmt, code: &mut String) -> Result<()> {
        let Stmt::Local {
            ty: None,
            binding: Binding::One(name),
            value: Some(value),
            mutable,
        } = statement
        else {
            return Err("native ready task requires inferred locals".into());
        };
        self.check_new_local(&name.text)?;
        if *mutable {
            return self.value_local(&name.text, value, true, code);
        }
        let rendered = if let Some(rendered) = self.task_alias_local(&name.text, value)? {
            rendered
        } else if let Some(rendered) = self.completion_source_local(value)? {
            self.completion_sources.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.completion_error_local(value)? {
            self.completion_errors.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.completion_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.cancellation_source_local(value)? {
            self.cancellation_sources.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.cancellation_token_local(value)? {
            self.cancellation_tokens.insert(name.text.clone());
            rendered
        } else if let Some((binding, rendered)) = self.channel_local(value)? {
            self.channel_bindings.insert(name.text.clone(), binding);
            rendered
        } else if let Some(Type::Nullable(item)) = self.types.of(value)
            && let Some(rendered) = self.channel_nullable(value)?
        {
            self.nullable_channel_locals
                .insert(name.text.clone(), item.as_ref().clone());
            self.locals.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.channel_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if let Some((rendered, _)) = self.joined_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.joined_array_local(value)? {
            self.joined_arrays.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.selected_task_local(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.semaphore_local(value)? {
            self.semaphores.insert(name.text.clone());
            self.checks_failure = true;
            rendered
        } else if let Some(rendered) = self.semaphore_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.signal_local(value)? {
            self.signals.insert(name.text.clone());
            self.checks_failure = true;
            rendered
        } else if let Some(rendered) = self.signal_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.countdown_local(value)? {
            self.countdowns.insert(name.text.clone());
            self.checks_failure = true;
            rendered
        } else if let Some(rendered) = self.countdown_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if let Some(rendered) = self.pool_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if self.yield_operation(value)? {
            self.materialized_tasks.insert(name.text.clone());
            "::yog_script_runtime::Task::<()>::start_yield()".into()
        } else if let Some(rendered) = self.delay_task(value)? {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if self.runtime_linked
            && let Some((rendered, _)) = self.checked_async_task(value)?
        {
            self.materialized_tasks.insert(name.text.clone());
            rendered
        } else if matches!(self.checked(value)?, Type::Own(task, _) if task == TASK) {
            let rendered = self.construct_ready(value)?;
            self.tasks.insert(name.text.clone());
            rendered
        } else {
            let rendered = self.copy_expression(value)?;
            self.locals.insert(name.text.clone());
            rendered
        };
        let _ = writeln!(code, "let {} = {rendered};", emit::ident("v", &name.text)?);
        Ok(())
    }

    /// Immutable aliases of proven copy-valued/void task locals or an exact
    /// nested task handle from WhenAny share the same completion. An inline
    /// ready task copies only the already-computed value. Array results
    /// remain excluded until their aliasing and escape rules are proven.
    fn task_alias_local(&mut self, name: &str, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Ident(source) = &value.kind else {
            return Ok(None);
        };
        if !self.types.is_local(value)
            || self.types.conversion(value).is_some()
            || self.types.recast(value).is_some()
            || self.types.operator(value).is_some()
        {
            return Ok(None);
        }
        if self.tasks.contains(source) {
            let Type::Own(owner, args) = self.checked(value)? else {
                return Err("native ready alias requires Task".into());
            };
            if owner != TASK || args.len() != 1 {
                return Err("native ready alias requires an exact copy-valued Task".into());
            }
            self.value_type(&args[0])?;
            self.tasks.insert(name.to_owned());
            return Ok(Some(format!("{}.clone()", emit::ident("v", source)?)));
        }
        if let Some((task, kind)) = self.materialized_task(value)? {
            if !matches!(
                kind,
                Materialized::Value | Materialized::Void | Materialized::Nested
            ) {
                return Err(
                    "native task alias requires an exact copy-valued, void or nested Task handle"
                        .into(),
                );
            }
            self.materialized_tasks.insert(name.to_owned());
            return Ok(Some(format!("{task}.clone()")));
        }
        Ok(None)
    }

    fn check_new_local(&self, name: &str) -> Result<()> {
        if self.locals.contains(name)
            || self.tasks.contains(name)
            || self.pending_inputs.contains(name)
            || self.materialized_tasks.contains(name)
            || self.joined_arrays.contains(name)
            || self.cancellation_tokens.contains(name)
            || self.cancellation_sources.contains(name)
            || self.completion_sources.contains(name)
            || self.completion_errors.contains(name)
            || self.message_inputs.contains(name)
            || self.delay_inputs.contains_key(name)
            || self.channel_bindings.contains_key(name)
            || self.semaphores.contains(name)
            || self.signals.contains(name)
            || self.countdowns.contains(name)
        {
            return Err("native ready task locals must not shadow one another".into());
        }
        Ok(())
    }

    /// Copy-valued state is stored in the enclosing frame, not in a separate
    /// task. Mutable references, nullable and object locals are excluded.
    fn value_local(
        &mut self,
        name: &str,
        value: &Expr,
        mutable: bool,
        code: &mut String,
    ) -> Result<()> {
        self.check_new_local(name)?;
        self.value_type(self.checked(value)?)?;
        let rendered = self.copy_expression(value)?;
        self.locals.insert(name.to_owned());
        if mutable {
            self.mutable_values.insert(name.to_owned());
        }
        let mutability = if mutable { "mut " } else { "" };
        let _ = writeln!(
            code,
            "let {mutability}{} = {rendered};",
            emit::ident("v", name)?
        );
        Ok(())
    }

    fn value_assignment(&self, statement: &Stmt, code: &mut String) -> Result<bool> {
        let Stmt::Assign { place, op, value } = statement else {
            return Ok(false);
        };
        let ExprKind::Ident(name) = &place.kind else {
            return Err("native async assignment requires a value local".into());
        };
        if !self.mutable_values.contains(name)
            || !self.types.is_local(place)
            || self.types.assigned(place).is_some()
        {
            return Err("native async assignment requires a checked mutable value local".into());
        }
        let ty = self.checked(place)?;
        self.value_type(ty)?;
        if self.checked(value)? != ty {
            return Err("native async assignment requires an exact value type".into());
        }
        let dest = emit::ident("v", name)?;
        let value = self.copy_expression(value)?;
        let rhs = match op {
            Some(BinOp::Div | BinOp::Rem) if !matches!(ty, Type::F32 | Type::F64) => {
                return Err("native async assignment rejects possibly failing division".into());
            }
            Some(op) => {
                emit::local_scalar(ty)?;
                emit::binary(*op, ty, &dest, &value)?
            }
            None => value,
        };
        let _ = writeln!(code, "{dest} = {rhs};");
        Ok(true)
    }

    fn checked<'a>(&'a self, value: &Expr) -> Result<&'a Type> {
        if self.types.operator(value).is_some()
            || self.types.conversion(value).is_some()
            || self.types.recast(value).is_some()
        {
            return Err(
                "native ready task cannot erase conversions or overloaded operators".into(),
            );
        }
        self.types
            .of(value)
            .ok_or("native ready task requires a checked expression".into())
    }

    fn copy_expression(&self, value: &Expr) -> Result<String> {
        self.value_type(self.checked(value)?)?;
        if let Some(record) = self.record_expression(value)? {
            return Ok(record);
        }
        if let Some(array) = self.joined_array_value(value)? {
            return Ok(array);
        }
        if let Some(status) = self.materialized_status(value)? {
            return Ok(status);
        }
        if let Some(property) = self.cancellation_scalar(value)? {
            return Ok(property);
        }
        if let Some(operation) = self.completion_scalar(value)? {
            return Ok(operation);
        }
        if let Some(operation) = self.channel_scalar(value)? {
            return Ok(operation);
        }
        if let Some(operation) = self.semaphore_scalar(value)? {
            return Ok(operation);
        }
        if let Some(operation) = self.signal_scalar(value)? {
            return Ok(operation);
        }
        if let Some(operation) = self.countdown_scalar(value)? {
            return Ok(operation);
        }
        if self.scope.instance_receiver && self.scope.instance_field(value, self.types).is_some() {
            return emit::expression(value, self.types, self.scope);
        }
        match &value.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Unit { .. } => {
                emit::expression(value, self.types, &emit::Scope::default())
            }
            ExprKind::Ident(name) if self.locals.contains(name) && self.types.is_local(value) => {
                let local = emit::ident("v", name)?;
                if let Some(item) = self.nullable_channel_locals.get(name) {
                    if self.checked(value)? != item {
                        return Err("native nullable channel local requires a proven value".into());
                    }
                    Ok(format!(
                        "{local}.expect(\"checked non-null channel value\")"
                    ))
                } else {
                    Ok(local)
                }
            }
            ExprKind::Unary {
                op: UnOp::Await,
                expr,
            } => self.await_ready(expr),
            ExprKind::Binary { op, left, right } => {
                self.binary(*op, left, right, self.checked(value)?)
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                expr,
            } => match self.checked(expr)? {
                Type::I32 | Type::I64 => {
                    Ok(format!("({}).wrapping_neg()", self.copy_expression(expr)?))
                }
                Type::F32 | Type::F64 => Ok(format!("(-({}))", self.copy_expression(expr)?)),
                _ => Err("unsupported native ready task negation".into()),
            },
            ExprKind::Unary {
                op: UnOp::Not,
                expr,
            } if self.checked(expr)? == &Type::Bool => {
                Ok(format!("(!({}))", self.copy_expression(expr)?))
            }
            _ => Err(
                "native ready task cannot prove this expression completes without failure".into(),
            ),
        }
    }

    fn binary(&self, op: BinOp, left: &Expr, right: &Expr, result: &Type) -> Result<String> {
        if let Some(rendered) = self.channel_nullable_binary(op, left, right)? {
            return Ok(rendered);
        }
        let left_kind = self.checked(left)?;
        let right_kind = self.checked(right)?;
        emit::local_scalar(left_kind)?;
        emit::local_scalar(right_kind)?;
        // IEEE floating division and remainder never fault, including zero
        // divisors. Integral division remains outside this ready subset.
        if matches!(op, BinOp::Div | BinOp::Rem)
            && !matches!(
                (left_kind, right_kind),
                (Type::F32, Type::F32) | (Type::F64, Type::F64)
            )
        {
            return Err("native ready task rejects possibly failing division".into());
        }
        emit::checked_binary(
            op,
            (left_kind, right_kind),
            result,
            (&self.copy_expression(left)?, &self.copy_expression(right)?),
        )
    }

    fn await_ready(&self, task: &Expr) -> Result<String> {
        if let Some(operation) = self.channel_await(task, channel::AwaitKind::Expression)? {
            return Ok(operation);
        }
        if let Some((task, kind)) = self.materialized_task(task)? {
            if kind != Materialized::Value {
                return Err("native Task does not have a directly copyable result".into());
            }
            self.suspends.set(true);
            return Ok(format!("({task}.observe_value().await?)"));
        }
        let rendered = match &task.kind {
            ExprKind::Ident(name) if self.tasks.contains(name) && self.types.is_local(task) => {
                emit::ident("v", name)?
            }
            _ => self.construct_ready(task)?,
        };
        Ok(format!("({rendered}).result()"))
    }

    /// A materialized operation uses the runtime Task result, not the
    /// always-ready inline value representation used by Task.FromResult.
    fn materialized_task(&self, value: &Expr) -> Result<Option<(String, Materialized)>> {
        if self.runtime_linked
            && let Some(task) = self.checked_async_task(value)?
        {
            return Ok(Some(task));
        }
        if let Some(task) = self.pool_task(value)? {
            return Ok(Some((task, Materialized::Value)));
        }
        if let Some(task) = self.semaphore_task(value)? {
            return Ok(Some((task, Materialized::Void)));
        }
        if let Some(task) = self.signal_task(value)? {
            return Ok(Some((task, Materialized::Void)));
        }
        if let Some(task) = self.countdown_task(value)? {
            return Ok(Some((task, Materialized::Void)));
        }
        if let Some(task) = self.joined_task(value)? {
            return Ok(Some(task));
        }
        if let Some(task) = self.completion_task(value)? {
            let Type::Own(_, args) = self.checked(value)? else {
                unreachable!("checked completion Task")
            };
            return Ok(Some((
                task,
                if args.is_empty() {
                    Materialized::Void
                } else {
                    Materialized::Value
                },
            )));
        }
        let ExprKind::Ident(name) = &value.kind else {
            return Ok(None);
        };
        if !(self.materialized_tasks.contains(name) || self.pending_inputs.contains(name))
            || !self.types.is_local(value)
        {
            return Ok(None);
        }
        let Type::Own(owner, args) = self.checked(value)? else {
            return Err("native materialized binding requires Task".into());
        };
        if owner != TASK {
            return Err("native materialized binding requires Task".into());
        }
        let kind = match args.as_slice() {
            [] => Materialized::Void,
            [Type::Array(item, 1)] if self.value_type(item).is_ok() => Materialized::Array,
            [Type::Own(owner, items)]
                if owner == TASK
                    && items.len() <= 1
                    && items.iter().all(|item| self.value_type(item).is_ok()) =>
            {
                Materialized::Nested
            }
            [item] if self.value_type(item).is_ok() => Materialized::Value,
            _ => {
                return Err(
                    "native materialized binding requires an exact supported Task shape".into(),
                );
            }
        };
        Ok(Some((emit::ident("v", name)?, kind)))
    }

    fn materialized_status(&self, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
        else {
            return Ok(None);
        };
        let Some((task, _)) = self.materialized_task(expr)? else {
            return Ok(None);
        };
        let status = match name.text.as_str() {
            "IsCompleted" => "is_completed",
            "IsCompletedSuccessfully" => "is_completed_successfully",
            "IsFaulted" => "is_faulted",
            "IsCanceled" => "is_cancelled",
            _ => return Ok(None),
        };
        if self.checked(value)? != &Type::Bool {
            return Err("native Task status requires the checked bool property".into());
        }
        Ok(Some(format!("{task}.{status}()")))
    }

    fn construct_ready(&self, value: &Expr) -> Result<String> {
        if !self.runtime_linked
            && let Some((task, _)) = self.checked_async_task(value)?
        {
            return Ok(task);
        }
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native await requires a proven ready Task.FromResult".into());
        };
        let callee = match &callee.kind {
            ExprKind::TypeArgs { expr, .. } => expr.as_ref(),
            _ => callee.as_ref(),
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("native await requires a proven ready Task.FromResult".into());
        };
        let [arg] = args.as_slice() else {
            return Err("native ready task requires a single copy-value argument".into());
        };
        let method = self
            .types
            .method(value)
            .ok_or("native ready task requires resolved FromResult")?;
        if name.text != FROM_RESULT
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == TASK)
            || self.types.is_local(expr)
            || method.owner.as_deref() != Some(TASK)
            || method.owner_arity != 0
            || method.name != FROM_RESULT
            || method.extension
            || method.generics != 1
            || method.rest_from.is_some()
            || arg.pass.is_some()
            || arg.name.is_some()
        {
            return Err("native await requires the bundled Task.FromResult".into());
        }
        let item = self.checked(&arg.value)?;
        if method.type_args.as_slice() != std::slice::from_ref(item)
            || self.checked(value)? != &Type::Own(TASK.to_owned(), vec![item.clone()])
        {
            return Err("native ready task requires an exact copy value".into());
        }
        self.uses_ready.set(true);
        Ok(format!(
            "YogTask::ready({})",
            self.copy_expression(&arg.value)?
        ))
    }
}
