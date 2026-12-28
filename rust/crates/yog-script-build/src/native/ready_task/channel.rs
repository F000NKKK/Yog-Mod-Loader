//! Checked channel values and task operations. Immediate awaits fuse into
//! the enclosing frame; observable operations belong to the shared channel.

mod factory;
mod iteration;

use std::fmt::Write;
use yog_script_analyze::{
    Type, Types,
    ast::{self, Arg, BinOp, Expr, ExprKind, Stmt, TypeKind},
};
use yog_script_ids::system::{CANCELLATION_TOKEN, CHANNEL, CHANNEL_READER, CHANNEL_WRITER, TASK};

use super::{ReadyBody, Result, copy_value, emit};

#[derive(Clone)]
pub(super) struct Binding {
    owner: &'static str,
    item_layout: String,
}

impl Binding {
    pub(super) fn from_source(scope: &emit::Scope<'_>, ty: &ast::Type) -> Result<Option<Self>> {
        let TypeKind::Path { path, args } = &ty.kind else {
            return Ok(None);
        };
        let [name] = path.as_slice() else {
            return Ok(None);
        };
        let Some(owner) = owner(&name.text) else {
            return Ok(None);
        };
        let [item] = args.as_slice() else {
            return Err("native channel requires one supported copy item".into());
        };
        let item_layout = copy_value::declaration(scope, item)?;
        Ok(Some(Self { owner, item_layout }))
    }

    fn from_checked(scope: &emit::Scope<'_>, ty: &Type) -> Result<Option<Self>> {
        let Type::Own(name, items) = ty else {
            return Ok(None);
        };
        let Some(owner) = owner(name) else {
            return Ok(None);
        };
        let [item] = items.as_slice() else {
            return Err("native channel requires one checked item".into());
        };
        Ok(Some(Self {
            owner,
            item_layout: copy_value::checked(scope, item)?,
        }))
    }

    pub(super) fn rust_type(&self) -> String {
        format!("::yog_script_runtime::{}<{}>", self.owner, self.item_layout)
    }

    pub(super) fn bundled(&self, types: &Types) -> bool {
        if self.owner == CHANNEL {
            types.library_channel_factory()
        } else {
            types.library_channels()
        }
    }

    fn matches(&self, scope: &emit::Scope<'_>, checked: &Type) -> bool {
        matches!(checked, Type::Own(owner, items) if owner == self.owner
            && matches!(items.as_slice(), [item] if copy_value::checked(scope, item).as_deref().ok() == Some(self.item_layout.as_str())))
    }
}

fn owner(name: &str) -> Option<&'static str> {
    match name {
        CHANNEL => Some(CHANNEL),
        CHANNEL_READER => Some(CHANNEL_READER),
        CHANNEL_WRITER => Some(CHANNEL_WRITER),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AwaitKind {
    Statement,
    Expression,
}

enum Operation {
    Read(String, Option<String>),
    Wait(String, Option<String>),
    Write(String, String, Option<String>),
    Completion(String),
}

struct EndpointCall<'a> {
    receiver: String,
    endpoint: Binding,
    name: &'a str,
    args: &'a [Arg],
    item: &'a Type,
    taken: &'a [Type],
    result: &'a Type,
}

impl ReadyBody<'_> {
    /// A root local's endpoint access is proven by the bundled root type;
    /// arbitrary accessors, aliases and object construction are not inferred.
    fn channel_receiver(&self, expr: &Expr) -> Result<Option<(Binding, String)>> {
        let (binding, rendered) = match &expr.kind {
            ExprKind::Ident(name) => {
                let Some(binding) = self.channel_bindings.get(name) else {
                    return Ok(None);
                };
                if !self.types.is_local(expr) {
                    return Err("native channel receiver requires a checked local".into());
                }
                (binding.clone(), emit::ident("v", name)?)
            }
            ExprKind::Member {
                expr: root,
                name,
                safe: false,
            } => {
                let Some((root_binding, root)) = self.channel_receiver(root)? else {
                    return Ok(None);
                };
                if root_binding.owner != CHANNEL {
                    return Ok(None);
                }
                let (owner, getter) = match name.text.as_str() {
                    "Reader" => (CHANNEL_READER, "reader"),
                    "Writer" => (CHANNEL_WRITER, "writer"),
                    _ => return Ok(None),
                };
                let binding = Binding {
                    owner,
                    item_layout: root_binding.item_layout,
                };
                (binding, format!("{root}.{getter}()"))
            }
            _ => return Ok(None),
        };
        if !self.runtime_linked
            || !binding.bundled(self.types)
            || !binding.matches(self.scope, self.checked(expr)?)
        {
            return Err("native channel receiver must have the exact bundled type".into());
        }
        Ok(Some((binding, rendered)))
    }

    /// Forward only checked bundled channel handles. Existing locals remain
    /// available to the caller; Reader/Writer getters already share the state.
    pub(super) fn channel_argument(&self, value: &Expr) -> Result<String> {
        let (_, receiver) = self
            .channel_receiver(value)?
            .ok_or("native async call requires a checked channel handle")?;
        Ok(if matches!(value.kind, ExprKind::Ident(_)) {
            format!("{receiver}.clone()")
        } else {
            receiver
        })
    }

    pub(super) fn channel_local(&mut self, value: &Expr) -> Result<Option<(Binding, String)>> {
        // A checked local alias has reference semantics; move only the
        // new handle into the frame, never consume the original endpoint.
        if matches!(value.kind, ExprKind::Ident(_))
            && let Some((binding, receiver)) = self.channel_receiver(value)?
        {
            return Ok(Some((binding, format!("{receiver}.clone()"))));
        }
        if let Some(factory) = self.channel_factory(value)? {
            return Ok(Some(factory));
        }
        if matches!(value.kind, ExprKind::Member { .. }) {
            return self.channel_receiver(value);
        }
        Ok(None)
    }

    fn endpoint_call<'a>(&'a self, value: &'a Expr) -> Result<Option<EndpointCall<'a>>> {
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
        let Some((endpoint, receiver)) = self.channel_receiver(expr)? else {
            return Ok(None);
        };
        if endpoint.owner == CHANNEL {
            return Ok(None);
        }
        let method = self
            .types
            .method(value)
            .ok_or("native channel call requires a resolved method")?;
        let Type::Own(_, items) = self.checked(expr)? else {
            return Err("native channel requires checked endpoint".into());
        };
        let [item] = items.as_slice() else {
            return Err("native channel requires checked item".into());
        };
        if method.owner.as_deref() != Some(endpoint.owner)
            || method.owner_arity != 1
            || method.name != name.text
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || args
                .iter()
                .any(|arg| arg.pass.is_some() || arg.name.is_some())
        {
            return Err("native channel call requires the bundled endpoint method".into());
        }
        Ok(Some(EndpointCall {
            receiver,
            endpoint,
            name: &name.text,
            args,
            item,
            taken: &method.taken,
            result: self.checked(value)?,
        }))
    }

    /// One resolved operation is rendered either as a fused await or as a
    /// channel-owned, independently observable Task. The checks are shared.
    fn channel_operation(&self, value: &Expr) -> Result<Option<Operation>> {
        if let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
            && name.text == "Completion"
            && let Some((binding, receiver)) = self.channel_receiver(expr)?
        {
            if binding.owner != CHANNEL_READER || self.checked(value)? != &Type::own(TASK) {
                return Err("native channel completion must be the bundled reader property".into());
            }
            return Ok(Some(Operation::Completion(receiver)));
        }
        let Some(call) = self.endpoint_call(value)? else {
            return Ok(None);
        };
        let task_type = |items| Type::Own(TASK.to_owned(), items);
        let operation = match (call.endpoint.owner, call.name, call.args) {
            (CHANNEL_READER, "ReadAsync", [])
                if call.taken.is_empty() && *call.result == task_type(vec![call.item.clone()]) =>
            {
                Operation::Read(call.receiver, None)
            }
            (CHANNEL_READER, "WaitToReadAsync", [])
                if call.taken.is_empty() && *call.result == task_type(vec![Type::Bool]) =>
            {
                Operation::Wait(call.receiver, None)
            }
            (CHANNEL_READER, "ReadAsync", [token])
                if call.taken == [Type::own(CANCELLATION_TOKEN)]
                    && *call.result == task_type(vec![call.item.clone()]) =>
            {
                Operation::Read(
                    call.receiver,
                    Some(
                        self.token_expression(&token.value)?
                            .ok_or("native receive requires a checked cancellation token")?,
                    ),
                )
            }
            (CHANNEL_READER, "WaitToReadAsync", [token])
                if call.taken == [Type::own(CANCELLATION_TOKEN)]
                    && *call.result == task_type(vec![Type::Bool]) =>
            {
                Operation::Wait(
                    call.receiver,
                    Some(
                        self.token_expression(&token.value)?
                            .ok_or("native readiness requires a checked cancellation token")?,
                    ),
                )
            }
            (CHANNEL_WRITER, "WriteAsync", [arg])
                if call.taken == std::slice::from_ref(call.item)
                    && self.checked(&arg.value)? == call.item
                    && *call.result == task_type(Vec::new()) =>
            {
                Operation::Write(call.receiver, self.copy_expression(&arg.value)?, None)
            }
            (CHANNEL_WRITER, "WriteAsync", [arg, token])
                if call.taken == [call.item.clone(), Type::own(CANCELLATION_TOKEN)]
                    && self.checked(&arg.value)? == call.item
                    && *call.result == task_type(Vec::new()) =>
            {
                Operation::Write(
                    call.receiver,
                    self.copy_expression(&arg.value)?,
                    Some(
                        self.token_expression(&token.value)?
                            .ok_or("native send requires a checked cancellation token")?,
                    ),
                )
            }
            (_, "ReadAsync" | "WaitToReadAsync" | "WriteAsync", _) => {
                return Err("unsupported native asynchronous channel operation".into());
            }
            _ => return Ok(None),
        };
        Ok(Some(operation))
    }

    pub(super) fn channel_task(&self, value: &Expr) -> Result<Option<String>> {
        Ok(self
            .channel_operation(value)?
            .map(|operation| match operation {
                Operation::Read(receiver, None) => format!("{receiver}.read_task()"),
                Operation::Read(receiver, Some(token)) => {
                    format!("{receiver}.read_task_cancellable(&{token})")
                }
                Operation::Wait(receiver, None) => format!("{receiver}.wait_to_read_task()"),
                Operation::Wait(receiver, Some(token)) => {
                    format!("{receiver}.wait_to_read_task_cancellable(&{token})")
                }
                Operation::Write(receiver, item, None) => format!("{receiver}.write_task({item})"),
                Operation::Write(receiver, item, Some(token)) => {
                    format!("{receiver}.write_task_cancellable({item}, &{token})")
                }
                Operation::Completion(receiver) => format!("{receiver}.completion()"),
            }))
    }

    pub(super) fn channel_await(&self, value: &Expr, kind: AwaitKind) -> Result<Option<String>> {
        let Some(operation) = self.channel_operation(value)? else {
            return Ok(None);
        };
        let rendered = match (operation, kind) {
            (Operation::Read(receiver, None), AwaitKind::Expression) => {
                format!("({receiver}.read().await?)")
            }
            (Operation::Wait(receiver, None), AwaitKind::Expression) => {
                format!("({receiver}.wait_to_read().await)")
            }
            (Operation::Read(receiver, Some(token)), AwaitKind::Expression) => {
                format!("({receiver}.read_cancellable(&{token}).await?)")
            }
            (Operation::Wait(receiver, Some(token)), AwaitKind::Expression) => {
                format!("({receiver}.wait_to_read_cancellable(&{token}).await?)")
            }
            (Operation::Write(receiver, item, None), AwaitKind::Statement) => {
                format!("{receiver}.write({item}).await?")
            }
            (Operation::Write(receiver, item, Some(token)), AwaitKind::Statement) => {
                format!("{receiver}.write_cancellable({item}, &{token}).await?")
            }
            (Operation::Completion(receiver), AwaitKind::Statement) => {
                format!("let _ = {receiver}.completion().observe().await?")
            }
            _ => return Err("unsupported native immediately awaited channel operation".into()),
        };
        self.suspends.set(true);
        Ok(Some(rendered))
    }

    /// TryRead consumes exactly one immediate item, without registering
    /// a pending receive. Its Option may stay in an immutable copy-valued local
    /// or be consumed by a checked null test or coalescing expression.
    pub(super) fn channel_nullable(&self, value: &Expr) -> Result<Option<String>> {
        let checked = self.checked(value)?;
        if let ExprKind::Ident(name) = &value.kind
            && let Some(item) = self.nullable_channel_locals.get(name)
            && checked.non_null() == item
            && self.types.is_local(value)
        {
            return Ok(Some(emit::ident("v", name)?));
        }
        let Type::Nullable(item) = checked else {
            return Ok(None);
        };
        self.value_type(item)?;
        let Some(call) = self.endpoint_call(value)? else {
            return Ok(None);
        };
        match (call.endpoint.owner, call.name, call.args) {
            (CHANNEL_READER, "TryRead", [])
                if call.taken.is_empty() && call.item == item.as_ref() =>
            {
                Ok(Some(format!("{}.try_read()", call.receiver)))
            }
            _ => Err("unsupported native nullable channel value".into()),
        }
    }

    pub(super) fn channel_nullable_binary(
        &self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
    ) -> Result<Option<String>> {
        let (a, b) = (self.checked(left)?, self.checked(right)?);
        if op == BinOp::Coalesce
            && a.non_null() == b
            && let Some(read) = self.channel_nullable(left)?
        {
            // A match, not a closure: the fallback may itself suspend.
            return Ok(Some(format!(
                "(match {read} {{ Some(value) => value, None => {} }})",
                self.copy_expression(right)?
            )));
        }
        if matches!(op, BinOp::Eq | BinOp::NotEq) {
            let nullable = match (a, b) {
                (Type::Nullable(_), Type::Null) => left,
                (Type::Null, Type::Nullable(_)) => right,
                _ => return Ok(None),
            };
            if let Some(read) = self.channel_nullable(nullable)? {
                let check = if op == BinOp::Eq {
                    "is_none"
                } else {
                    "is_some"
                };
                return Ok(Some(format!("({read}).{check}()")));
            }
        }
        Ok(None)
    }

    pub(super) fn channel_scalar(&self, value: &Expr) -> Result<Option<String>> {
        if let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
            && name.text == "Count"
            && let Some((binding, receiver)) = self.channel_receiver(expr)?
        {
            if binding.owner != CHANNEL_READER || self.checked(value)? != &Type::I32 {
                return Err("native channel count must be the bundled reader property".into());
            }
            return Ok(Some(format!(
                "i32::try_from({receiver}.count()).expect(\"channel count exceeds i32\")"
            )));
        }
        let Some(call) = self.endpoint_call(value)? else {
            return Ok(None);
        };
        match (call.endpoint.owner, call.name, call.args) {
            (CHANNEL_WRITER, "TryWrite", [item])
                if call.taken == std::slice::from_ref(call.item)
                    && self.checked(&item.value)? == call.item
                    && *call.result == Type::Bool =>
            {
                Ok(Some(format!(
                    "{}.try_write({}).is_ok()",
                    call.receiver,
                    self.copy_expression(&item.value)?
                )))
            }
            _ => Err("unsupported native synchronous channel value".into()),
        }
    }

    pub(super) fn channel_statement(&self, statement: &Stmt, code: &mut String) -> Result<bool> {
        let Stmt::Expr(value) = statement else {
            return Ok(false);
        };
        let Some(call) = self.endpoint_call(value)? else {
            return Ok(false);
        };
        match (call.endpoint.owner, call.name, call.args) {
            (CHANNEL_WRITER, "Complete", [])
                if call.taken.is_empty() && *call.result == Type::Void =>
            {
                let _ = writeln!(code, "let _ = {}.complete();", call.receiver);
                Ok(true)
            }
            (CHANNEL_READER, "TryRead", []) => {
                let operation = self
                    .channel_nullable(value)?
                    .ok_or("native channel read needs a checked nullable result")?;
                let _ = writeln!(code, "let _ = {operation};");
                Ok(true)
            }
            (CHANNEL_WRITER, "TryWrite", [_]) => {
                let operation = self
                    .channel_scalar(value)?
                    .ok_or("native channel write needs a checked result")?;
                let _ = writeln!(code, "let _ = {operation};");
                Ok(true)
            }
            _ => Err("unsupported native synchronous channel statement".into()),
        }
    }
}
