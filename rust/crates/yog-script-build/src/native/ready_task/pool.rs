//! Task.Run is a real scheduled job, not an eager FromResult alias.
//! The first supported delegate is a synchronous immutable copy expression.
use yog_script_analyze::{
    Type,
    ast::{Expr, ExprKind, LambdaBody, UnOp},
};
use yog_script_ids::system::{FUNC, TASK};

use super::{ReadyBody, Result};

impl ReadyBody<'_> {
    pub(super) fn pool_task(&self, value: &Expr) -> Result<Option<String>> {
        let Some(method) = self.types.method(value) else {
            return Ok(None);
        };
        if method.owner.as_deref() != Some(TASK) || method.name != "Run" {
            return Ok(None);
        }
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native Task.Run requires a direct bundled call".into());
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("native Task.Run requires a direct bundled call".into());
        };
        let Type::Own(owner, items) = self.checked(value)? else {
            return Err("native Task.Run requires a checked Task result".into());
        };
        let [item] = items.as_slice() else {
            return Err("native Task.Run currently requires a copy-valued result".into());
        };
        let [arg] = args.as_slice() else {
            return Err("native Task.Run requires one delegate".into());
        };
        let delegate = Type::Fn(Vec::new(), Box::new(item.clone()));
        if !self.runtime_linked {
            return Err(
                "native ready task cannot schedule Task.Run without runtime-backed lowering".into(),
            );
        }
        if !self.types.library_tasks()
            || self.scope.instance_receiver
            || !matches!(&expr.kind, ExprKind::Ident(receiver) if receiver == TASK && !self.types.is_local(expr))
            || name.text != "Run"
            || owner != TASK
            || method.owner_arity != 0
            || method.extension
            || method.generics != 1
            || method.rest_from.is_some()
            || !matches!(&method.ret, Type::Own(name, args) if name == TASK && matches!(args.as_slice(), [Type::Param(_)]))
            || method.taken.as_slice() != [Type::Own(FUNC.to_owned(), vec![item.clone()])]
            || arg.name.is_some()
            || arg.pass.is_some()
            || self.types.of(&arg.value) != Some(&delegate)
        {
            return Err(
                "native Task.Run requires the exact bundled runtime-linked delegate".into(),
            );
        }
        let ExprKind::Lambda {
            params,
            body: LambdaBody::Expr(body),
            asynchronous: false,
        } = &arg.value.kind
        else {
            return Err("native Task.Run requires a synchronous expression lambda".into());
        };
        if !params.is_empty() || self.checked(body)? != item {
            return Err("native Task.Run delegate requires its exact copy return type".into());
        }
        self.value_type(item)?;
        self.pool_value(body)?;
        let expression = self.copy_expression(body)?;
        Ok(Some(format!(
            "::yog_script_runtime::Task::run(move || {{ {expression} }})"
        )))
    }

    /// The body is a pure tree over immutable copy bindings. No mutable
    /// captures, instance receiver, host effect or nested suspension is
    /// silently turned into a by-value capture on another thread.
    fn pool_value(&self, value: &Expr) -> Result<()> {
        self.value_type(self.checked(value)?)?;
        match &value.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) => Ok(()),
            ExprKind::Ident(name)
                if self.locals.contains(name)
                    && self.types.is_local(value)
                    && !self.mutable_values.contains(name)
                    && !self.nullable_channel_locals.contains_key(name) =>
            {
                Ok(())
            }
            ExprKind::Binary { left, right, .. } => {
                self.pool_value(left)?;
                self.pool_value(right)
            }
            ExprKind::Unary {
                op: UnOp::Neg | UnOp::Not,
                expr,
            } => self.pool_value(expr),
            ExprKind::New {
                args: Some(args),
                init,
                items,
                ..
            } if init.is_empty()
                && items.is_empty()
                && self.scope.record_name(self.checked(value)?).is_some() =>
            {
                for arg in args {
                    if arg.name.is_some() || arg.pass.is_some() {
                        return Err("native Task.Run record requires positional copy values".into());
                    }
                    self.pool_value(&arg.value)?;
                }
                Ok(())
            }
            ExprKind::Member {
                expr, safe: false, ..
            } if self.scope.record_name(self.checked(expr)?).is_some() => self.pool_value(expr),
            _ => Err(
                "native Task.Run captures only immutable copy values and pure expressions".into(),
            ),
        }
    }
}
