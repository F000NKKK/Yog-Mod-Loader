//! Checked cooperative Task.Yield: no timer driver and no extra child task
//! when the operation is immediately awaited.

use yog_script_analyze::{
    Type,
    ast::{Expr, ExprKind},
};
use yog_script_ids::{members::YIELD_MEMBER, system::TASK};

use super::{ReadyBody, Result};

impl ReadyBody<'_> {
    pub(super) fn yield_operation(&self, value: &Expr) -> Result<bool> {
        let Some(method) = self.types.method(value) else {
            return Ok(false);
        };
        if method.owner.as_deref() != Some(TASK) || method.name != YIELD_MEMBER {
            return Ok(false);
        }
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native await requires resolved Task.Yield".into());
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("native await requires resolved Task.Yield".into());
        };
        let task = Type::own(TASK);
        if name.text != YIELD_MEMBER
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == TASK)
            || self.types.is_local(expr)
            || method.owner_arity != 0
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || !args.is_empty()
            || !method.params.is_empty()
            || method.ret != task
            || self.checked(value)? != &task
        {
            return Err("native await requires bundled Task.Yield".into());
        }
        if !self.runtime_linked {
            return Err("native await of Task.Yield requires runtime-backed lowering".into());
        }
        Ok(true)
    }
}
