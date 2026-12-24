//! Lower only explicit, checked cancellation points; do not inject implicit
//! cancellation between unrelated instructions or change observable awaits.

use std::fmt::Write;

use yog_script_analyze::{
    Type,
    ast::{self, ExprKind, Stmt, TypeKind},
};
use yog_script_ids::{members::THROW_IF_CANCELLATION_REQUESTED, system::CANCELLATION_TOKEN};

use super::{ReadyBody, Result, emit};

pub(super) fn is_token_type(ty: &ast::Type) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args }
        if path.len() == 1 && path[0].text == CANCELLATION_TOKEN && args.is_empty())
}

impl ReadyBody<'_> {
    pub(super) fn cancellation_statement(
        &mut self,
        statement: &Stmt,
        code: &mut String,
    ) -> Result<bool> {
        let Stmt::Expr(value) = statement else {
            return Ok(false);
        };
        let ExprKind::Call { callee, args } = &value.kind else {
            return Ok(false);
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Ok(false);
        };
        if name.text != THROW_IF_CANCELLATION_REQUESTED {
            return Ok(false);
        }
        let ExprKind::Ident(token) = &expr.kind else {
            return Err("native cancellation check requires a token parameter".into());
        };
        let method = self
            .types
            .method(value)
            .ok_or("native cancellation check requires a resolved method")?;
        if !self.runtime_linked
            || !self.types.library_cancellation_token()
            || !self.cancellation_inputs.contains(token)
            || !self.types.is_local(expr)
            || self.checked(expr)? != &Type::Own(CANCELLATION_TOKEN.to_owned(), Vec::new())
            || method.owner.as_deref() != Some(CANCELLATION_TOKEN)
            || method.owner_arity != 0
            || method.name != THROW_IF_CANCELLATION_REQUESTED
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || !method.params.is_empty()
            || !args.is_empty()
            || method.ret != Type::Void
            || self.checked(value)? != &Type::Void
        {
            return Err("native cancellation check requires the bundled CancellationToken.ThrowIfCancellationRequested()".into());
        }
        self.checks_cancellation = true;
        let _ = writeln!(
            code,
            "{}.throw_if_cancellation_requested()?;",
            emit::ident("v", token)?
        );
        Ok(true)
    }
}
