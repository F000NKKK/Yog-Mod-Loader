//! The native async subset borrows a completed copy-valued array. It never
//! exposes a mutable/escaping array or copies the result for another await.

use super::{Materialized, ReadyBody, Result, emit};
use yog_script_analyze::{
    Type,
    ast::{Expr, ExprKind, UnOp},
};

impl ReadyBody<'_> {
    pub(in crate::native::ready_task) fn joined_array_local(
        &self,
        value: &Expr,
    ) -> Result<Option<String>> {
        let Type::Array(item, 1) = self.checked(value)? else {
            return Ok(None);
        };
        self.value_type(item)?;
        let ExprKind::Unary {
            op: UnOp::Await,
            expr,
        } = &value.kind
        else {
            return Err(
                "native async copy-valued arrays must be awaited from a checked combination".into(),
            );
        };
        let Some((task, Materialized::Array)) = self.materialized_task(expr)? else {
            return Err("native async copy-valued array requires a WhenAll handle".into());
        };
        self.suspends.set(true);
        Ok(Some(format!("{task}.observe().await?")))
    }

    pub(in crate::native::ready_task) fn selected_task_local(
        &self,
        value: &Expr,
    ) -> Result<Option<String>> {
        let ExprKind::Unary {
            op: UnOp::Await,
            expr,
        } = &value.kind
        else {
            return Ok(None);
        };
        let Type::Own(owner, items) = self.checked(value)? else {
            return Ok(None);
        };
        if owner != yog_script_ids::system::TASK || items.len() > 1 {
            return Ok(None);
        }
        if let [item] = items.as_slice() {
            self.value_type(item)?;
        }
        let Some((task, Materialized::Nested)) = self.materialized_task(expr)? else {
            return Err("native nested Task local requires a WhenAny handle".into());
        };
        self.suspends.set(true);
        Ok(Some(format!("(*{task}.observe().await?).clone()")))
    }

    pub(in crate::native::ready_task) fn joined_array_value(
        &self,
        value: &Expr,
    ) -> Result<Option<String>> {
        let array = match &value.kind {
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } if name.text == "Length" => expr,
            ExprKind::Index {
                expr, safe: false, ..
            } => expr,
            _ => return Ok(None),
        };
        let ExprKind::Ident(name) = &array.kind else {
            return Ok(None);
        };
        if !self.joined_arrays.contains(name) || !self.types.is_local(array) {
            return Ok(None);
        }
        let Type::Array(item, 1) = self.checked(array)? else {
            return Err("native joined array has no checked copy-valued item".into());
        };
        self.value_type(item)?;
        let receiver = emit::ident("v", name)?;
        match &value.kind {
            ExprKind::Member { .. } if self.checked(value)? == &Type::I32 => {
                Ok(Some(format!("({receiver}.len() as i32)")))
            }
            ExprKind::Index { args, .. } => {
                let [index] = args.as_slice() else {
                    return Err("native joined array requires one index".into());
                };
                if self.checked(index)? != &Type::I32 || self.checked(value)? != item.as_ref() {
                    return Err("native joined array requires exact index and item types".into());
                }
                Ok(Some(format!(
                    "({receiver}.get(({}) as usize).copied().ok_or_else(|| ::yog_script_runtime::TaskError::fault(\"array index out of bounds\"))?)",
                    self.copy_expression(index)?
                )))
            }
            _ => Err("unsupported native joined array member".into()),
        }
    }
}
