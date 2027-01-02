//! Calls to checked static async methods within the selected native project.
//! Keep the target's eager task representation and ordinary argument order;
//! materialized runtime handles are shared rather than consumed.
use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind},
};
use yog_script_ids::{
    members::FROM_RESULT,
    system::{
        CANCELLATION_TOKEN, CHANNEL, CHANNEL_READER, CHANNEL_WRITER, COUNTDOWN, SEMAPHORE, SIGNAL,
        TASK,
    },
};

use super::{Materialized, ReadyBody, Result, emit};

impl ReadyBody<'_> {
    pub(super) fn checked_async_task(
        &self,
        value: &Expr,
    ) -> Result<Option<(String, Materialized)>> {
        let Some(method) = self.types.method(value) else {
            return Ok(None);
        };
        let Some(owner) = method.owner.as_deref() else {
            return Ok(None);
        };
        let same_class = Some(owner) == self.scope.owner;
        let selected = if same_class {
            self.scope
                .async_static_methods
                .contains(method.name.as_str())
        } else {
            self.scope.classes.is_some_and(|classes| {
                classes
                    .async_static_methods
                    .get(owner)
                    .is_some_and(|members| members.contains(method.name.as_str()))
            })
        };
        if !selected {
            return Ok(None);
        }
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native async call requires a resolved static call".into());
        };
        let direct = match &callee.kind {
            ExprKind::Ident(name) => {
                same_class && name == &method.name && !self.types.is_local(callee)
            }
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } => {
                name.text == method.name
                    && matches!(&expr.kind, ExprKind::Ident(receiver)
                        if receiver.as_str() == owner && !self.types.is_local(expr))
            }
            _ => false,
        };
        if !direct
            || method.owner_arity != 0
            || method.extension
            || method.generics != 0
            || method.overload != 0
            || method.rest_from.is_some()
            || method.taken.len() != args.len()
            || method.ret != *self.checked(value)?
        {
            return Err("native async call requires the exact selected static signature".into());
        }
        let kind = self.task_kind(&method.ret)?;
        let rendered = args
            .iter()
            .zip(&method.taken)
            .map(|(arg, expected)| self.async_argument(arg, expected))
            .collect::<Result<Vec<_>>>()?;
        let receiver = if same_class {
            "Self".to_owned()
        } else {
            format!("Ys{owner}")
        };
        Ok(Some((
            format!(
                "{receiver}::{}({})",
                emit::ident("ys", &method.name)?,
                rendered.join(", ")
            ),
            kind,
        )))
    }

    fn async_argument(&self, arg: &Arg, expected: &Type) -> Result<String> {
        if arg.name.is_some() || arg.pass.is_some() || self.checked(&arg.value)? != expected {
            return Err("native async call requires exact positional arguments".into());
        }
        if matches!(expected, Type::Own(owner, _) if owner == TASK) {
            if !self.runtime_linked {
                return Err("native Task arguments require runtime-backed lowering".into());
            }
            return self.task_argument(&arg.value, self.task_kind(expected)?);
        }
        if matches!(expected, Type::Own(owner, _) if matches!(owner.as_str(), CHANNEL | CHANNEL_READER | CHANNEL_WRITER))
        {
            return self.channel_argument(&arg.value);
        }
        if expected == &Type::own(CANCELLATION_TOKEN) {
            let token = self
                .token_expression(&arg.value)?
                .ok_or("native async call requires a checked cancellation token")?;
            // A local handle is shared; property access already returns a new
            // handle to the same token, or the standalone None token.
            return Ok(if matches!(arg.value.kind, ExprKind::Ident(_)) {
                format!("{token}.clone()")
            } else {
                token
            });
        }
        if expected == &Type::own(SEMAPHORE) {
            return self.semaphore_argument(&arg.value);
        }
        if expected == &Type::own(SIGNAL) {
            return self.signal_argument(&arg.value);
        }
        if expected == &Type::own(COUNTDOWN) {
            return self.countdown_argument(&arg.value);
        }
        self.value_type(expected)?;
        self.copy_expression(&arg.value)
    }

    /// Discarding an already-ready task performs its checked eager call
    /// exactly once. It must not manufacture a worker or discard an await.
    pub(super) fn ready_discard(&self, task: &Expr) -> Result<Option<String>> {
        if let ExprKind::Ident(name) = &task.kind
            && self.tasks.contains(name)
            && self.types.is_local(task)
        {
            return Ok(Some(emit::ident("v", name)?));
        }
        if !self.runtime_linked
            && let Some((task, _)) = self.checked_async_task(task)?
        {
            return Ok(Some(task));
        }
        if self.types.method(task).is_some_and(|method| {
            method.owner.as_deref() == Some(TASK) && method.name == FROM_RESULT
        }) {
            return self.construct_ready(task).map(Some);
        }
        Ok(None)
    }

    fn task_kind(&self, ty: &Type) -> Result<Materialized> {
        let Type::Own(owner, args) = ty else {
            return Err("native async call requires Task".into());
        };
        if owner != TASK {
            return Err("native async call requires bundled Task".into());
        }
        match args.as_slice() {
            [] => Ok(Materialized::Void),
            [item] if self.value_type(item).is_ok() => Ok(Materialized::Value),
            _ => Err("native async call requires scalar or void Task".into()),
        }
    }
}
