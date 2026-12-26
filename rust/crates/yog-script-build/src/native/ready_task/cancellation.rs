//! Checked source ownership and explicit cancellation points for compiled
//! scalar async frames. No implicit cancellation of unrelated operations.

use std::fmt::Write;

use yog_script_analyze::{
    Type,
    ast::{self, Arg, Expr, ExprKind, Stmt, TypeKind},
};
use yog_script_ids::{
    members::{DISPOSE, THROW_IF_CANCELLATION_REQUESTED},
    system::{CANCELLATION_TOKEN, CANCELLATION_TOKEN_SOURCE, TIME_SPAN},
};

use super::{ReadyBody, Result, delay::DelayInput, emit};

pub(super) fn is_token_type(ty: &ast::Type) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args }
        if path.len() == 1 && path[0].text == CANCELLATION_TOKEN && args.is_empty())
}

impl ReadyBody<'_> {
    /// Constructor and Linked locals own the authored disposal lease.
    /// Exact immutable aliases borrow that same frame-owned authority.
    pub(super) fn cancellation_source_local(&self, value: &Expr) -> Result<Option<String>> {
        if self.checked(value)? != &Type::own(CANCELLATION_TOKEN_SOURCE) {
            return Ok(None);
        }
        if matches!(value.kind, ExprKind::Ident(_))
            && self.types.conversion(value).is_none()
            && self.types.recast(value).is_none()
            && self.types.operator(value).is_none()
        {
            let source = self
                .source_expression(value)?
                .ok_or("native cancellation source alias requires a checked local")?;
            return Ok(Some(format!("&{source}")));
        }
        if self.types.is_linked_cancellation_source(value) {
            let ExprKind::Call { callee, args } = &value.kind else {
                return Err("native Linked requires the bundled factory call".into());
            };
            let ExprKind::Member {
                expr,
                name,
                safe: false,
            } = &callee.kind
            else {
                return Err("native Linked requires a static factory call".into());
            };
            if !matches!(&expr.kind, ExprKind::Ident(owner) if owner == CANCELLATION_TOKEN_SOURCE)
                || self.types.is_local(expr)
                || name.text != "Linked"
                || !self.runtime_linked
            {
                return Err("native Linked requires the bundled factory".into());
            }
            let [a, b] = args.as_slice() else {
                return Err("native Linked requires two tokens".into());
            };
            if a.name.is_some() || a.pass.is_some() || b.name.is_some() || b.pass.is_some() {
                return Err("native Linked requires positional tokens".into());
            }
            let a = self
                .token_expression(&a.value)?
                .ok_or("native Linked requires checked tokens")?;
            let b = self
                .token_expression(&b.value)?
                .ok_or("native Linked requires checked tokens")?;
            return Ok(Some(format!(
                "::yog_script_runtime::ScriptCancellationSource::linked(&{a}, &{b})"
            )));
        }
        let ExprKind::New {
            ty: Some(_),
            args: Some(args),
            init,
            items,
        } = &value.kind
        else {
            return Err("native cancellation source requires an owned constructor local".into());
        };
        if !self.runtime_linked
            || !self.types.library_cancellation_source()
            || !args.is_empty()
            || !init.is_empty()
            || !items.is_empty()
            || self.types.constructor(value) != Some(0)
        {
            return Err(
                "native cancellation source requires the bundled parameterless constructor".into(),
            );
        }
        Ok(Some(
            "::yog_script_runtime::ScriptCancellationSource::new()".into(),
        ))
    }

    fn source_expression(&self, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Ident(name) = &value.kind else {
            return Ok(None);
        };
        if !self.cancellation_sources.contains(name) {
            return Ok(None);
        }
        if !self.runtime_linked
            || !self.types.library_cancellation_source()
            || !self.types.is_local(value)
            || self.checked(value)? != &Type::own(CANCELLATION_TOKEN_SOURCE)
        {
            return Err("native cancellation source must be a checked owned local".into());
        }
        Ok(Some(emit::ident("v", name)?))
    }

    pub(super) fn cancellation_token_local(&self, value: &Expr) -> Result<Option<String>> {
        if self.checked(value)? != &Type::own(CANCELLATION_TOKEN) {
            return Ok(None);
        }
        // An exact checked immutable local shares the existing signal.
        // Clone the handle, never its source or cancellation state.
        if matches!(value.kind, ExprKind::Ident(_))
            && self.types.conversion(value).is_none()
            && self.types.recast(value).is_none()
            && self.types.operator(value).is_none()
        {
            let token = self
                .token_expression(value)?
                .ok_or("native cancellation token alias requires a checked local")?;
            return Ok(Some(format!("{token}.clone()")));
        }
        if !matches!(value.kind, ExprKind::Member { .. }) {
            return Err("native cancellation token local requires Token or None".into());
        }
        self.token_expression(value)
    }

    pub(super) fn token_expression(&self, value: &Expr) -> Result<Option<String>> {
        let rendered = match &value.kind {
            ExprKind::Ident(name)
                if self.cancellation_tokens.contains(name) && self.types.is_local(value) =>
            {
                emit::ident("v", name)?
            }
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } if name.text == "Token" => {
                let Some(source) = self.source_expression(expr)? else {
                    return Ok(None);
                };
                format!("{source}.token()")
            }
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } if name.text == "None"
                && matches!(&expr.kind, ExprKind::Ident(owner) if owner == CANCELLATION_TOKEN)
                && !self.types.is_local(expr) =>
            {
                "::yog_script_runtime::CancellationToken::none()".into()
            }
            _ => return Ok(None),
        };
        if !self.runtime_linked
            || !self.types.library_cancellation_token()
            || self.checked(value)? != &Type::own(CANCELLATION_TOKEN)
        {
            return Err("native cancellation token must have the exact bundled type".into());
        }
        Ok(Some(rendered))
    }

    pub(super) fn cancellation_scalar(&self, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
        else {
            return Ok(None);
        };
        let getter = match name.text.as_str() {
            "IsCancellationRequested" => "is_cancelled",
            "CanBeCanceled" => "can_be_cancelled",
            _ => return Ok(None),
        };
        let receiver = if let Some(token) = self.token_expression(expr)? {
            token
        } else if getter == "is_cancelled" {
            let Some(source) = self.source_expression(expr)? else {
                return Ok(None);
            };
            source
        } else {
            return Ok(None);
        };
        if self.checked(value)? != &Type::Bool {
            return Err("native cancellation status requires the bundled bool property".into());
        }
        Ok(Some(format!("{receiver}.{getter}()")))
    }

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
        if name.text == THROW_IF_CANCELLATION_REQUESTED {
            let token = self
                .token_expression(expr)?
                .ok_or("native cancellation check requires a checked token")?;
            self.validate_cancellation_call(
                value,
                args,
                CANCELLATION_TOKEN,
                THROW_IF_CANCELLATION_REQUESTED,
                &[],
            )?;
            self.checks_failure = true;
            let _ = writeln!(code, "{token}.throw_if_cancellation_requested()?;");
            return Ok(true);
        }
        let Some(source) = self.source_expression(expr)? else {
            return Ok(false);
        };
        match name.text.as_str() {
            "Cancel" => {
                self.validate_cancellation_call(
                    value,
                    args,
                    CANCELLATION_TOKEN_SOURCE,
                    "Cancel",
                    &[],
                )?;
                self.checks_failure = true;
                let _ = writeln!(code, "{source}.cancel()?;");
            }
            "CancelAfter" => {
                self.validate_cancellation_call(
                    value,
                    args,
                    CANCELLATION_TOKEN_SOURCE,
                    "CancelAfter",
                    &[Type::own(TIME_SPAN)],
                )?;
                let [arg] = args.as_slice() else {
                    return Err("native CancelAfter requires a TimeSpan parameter".into());
                };
                let ExprKind::Ident(duration) = &arg.value.kind else {
                    return Err("native CancelAfter requires a TimeSpan parameter".into());
                };
                if !self.types.library_time_span()
                    || !self.types.is_local(&arg.value)
                    || self.delay_inputs.get(duration) != Some(&DelayInput::TimeSpan)
                    || self.checked(&arg.value)? != &Type::own(TIME_SPAN)
                {
                    return Err("native CancelAfter requires the bundled TimeSpan parameter".into());
                }
                self.timers = true;
                self.checks_failure = true;
                let _ = writeln!(
                    code,
                    "{source}.cancel_after({})?;",
                    emit::ident("v", duration)?
                );
            }
            DISPOSE => {
                self.validate_cancellation_call(
                    value,
                    args,
                    CANCELLATION_TOKEN_SOURCE,
                    DISPOSE,
                    &[],
                )?;
                let _ = writeln!(code, "{source}.dispose();");
            }
            _ => return Err("unsupported native cancellation source operation".into()),
        }
        Ok(true)
    }

    fn validate_cancellation_call(
        &self,
        value: &Expr,
        args: &[Arg],
        owner: &str,
        name: &str,
        params: &[Type],
    ) -> Result<()> {
        let method = self
            .types
            .method(value)
            .ok_or("native cancellation requires a resolved method")?;
        if method.owner.as_deref() != Some(owner)
            || method.owner_arity != 0
            || method.name != name
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || method.params.as_slice() != params
            || args.len() != params.len()
            || args
                .iter()
                .any(|arg| arg.name.is_some() || arg.pass.is_some())
            || method.ret != Type::Void
            || self.checked(value)? != &Type::Void
        {
            return Err("native cancellation requires the exact bundled method".into());
        }
        Ok(())
    }
}
