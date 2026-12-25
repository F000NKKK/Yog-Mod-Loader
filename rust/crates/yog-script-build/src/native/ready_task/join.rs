//! Native lowering of the checked non-generic params Task[] overload.

use yog_script_analyze::{
    Type,
    ast::{Expr, ExprKind},
};
use yog_script_ids::{members::WHEN_ALL, system::TASK};

use super::{ReadyBody, Result};

impl ReadyBody<'_> {
    pub(super) fn joined_void_task(&self, value: &Expr) -> Result<Option<String>> {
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
        if name.text != WHEN_ALL
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == TASK)
            || self.types.is_local(expr)
        {
            return Ok(None);
        }
        let method = self
            .types
            .method(value)
            .ok_or("native WhenAll requires a resolved overload")?;
        if !self.runtime_linked
            || !self.types.library_tasks()
            || method.owner.as_deref() != Some(TASK)
            || method.owner_arity != 0
            || method.name != WHEN_ALL
            || method.extension
            || method.generics != 0
            || method.rest_from != Some(0)
            || self.checked(value)? != &Type::own(TASK)
            || method.ret != Type::own(TASK)
        {
            return Err(
                "native WhenAll requires the bundled non-generic params overload (--runtime)"
                    .into(),
            );
        }
        let tasks = args
            .iter()
            .map(|arg| {
                if arg.name.is_some()
                    || arg.pass.is_some()
                    || self.checked(&arg.value)? != &Type::own(TASK)
                {
                    return Err("native WhenAll requires positional void Task arguments".into());
                }
                let Some((rendered, false)) = self.materialized_task(&arg.value)? else {
                    return Err("native WhenAll requires materialized void Task handles".into());
                };
                Ok(if matches!(arg.value.kind, ExprKind::Ident(_)) {
                    format!("{rendered}.clone()")
                } else {
                    rendered
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(format!(
            "::yog_script_runtime::Task::when_all_void(&[{}])",
            tasks.join(", ")
        )))
    }
}
