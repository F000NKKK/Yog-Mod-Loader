//! Checked native countdown handles use the existing shared completion task.
use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind, Stmt, Type as SourceType, TypeKind},
};
use yog_script_ids::system::{COUNTDOWN, TASK};

use super::{ReadyBody, Result, emit};

pub(super) fn is_type(ty: &SourceType) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == COUNTDOWN && args.is_empty())
}

impl ReadyBody<'_> {
    fn countdown_receiver(&self, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Ident(name) = &value.kind else {
            return Ok(None);
        };
        if !self.countdowns.contains(name) {
            return Ok(None);
        }
        if !self.runtime_linked
            || !self.types.library_countdown()
            || !self.types.is_local(value)
            || self.checked(value)? != &Type::own(COUNTDOWN)
        {
            return Err("native Countdown requires its exact bundled local".into());
        }
        Ok(Some(emit::ident("v", name)?))
    }

    pub(super) fn countdown_argument(&self, value: &Expr) -> Result<String> {
        let receiver = self
            .countdown_receiver(value)?
            .ok_or("native async call requires a checked Countdown handle")?;
        Ok(format!("{receiver}.clone()"))
    }

    pub(super) fn countdown_local(&self, value: &Expr) -> Result<Option<String>> {
        if matches!(value.kind, ExprKind::Ident(_))
            && self.types.conversion(value).is_none()
            && self.types.recast(value).is_none()
            && self.types.operator(value).is_none()
            && let Some(receiver) = self.countdown_receiver(value)?
        {
            return Ok(Some(format!("{receiver}.clone()")));
        }
        let ExprKind::New {
            ty: Some(ty),
            args,
            init,
            items,
        } = &value.kind
        else {
            return Ok(None);
        };
        if !is_type(ty) {
            return Ok(None);
        }
        if !self.runtime_linked
            || !self.types.library_countdown()
            || self.checked(value)? != &Type::own(COUNTDOWN)
            || !init.is_empty()
            || !items.is_empty()
        {
            return Err("native Countdown requires bundled constructor and runtime linking".into());
        }
        let [initial] = args.as_deref().unwrap_or_default() else {
            return Err("native Countdown needs one initial count".into());
        };
        Ok(Some(format!(
            "::yog_script_runtime::Countdown::new({})?",
            self.countdown_count(initial)?
        )))
    }

    fn countdown_count(&self, arg: &Arg) -> Result<String> {
        if arg.pass.is_some() || arg.name.is_some() || self.checked(&arg.value)? != &Type::I32 {
            return Err("native Countdown requires an exact i32 argument".into());
        }
        self.copy_expression(&arg.value)
    }

    fn countdown_call(&self, value: &Expr) -> Result<Option<(String, CountdownCall)>> {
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
        let Some(receiver) = self.countdown_receiver(expr)? else {
            return Ok(None);
        };
        let method = self
            .types
            .method(value)
            .ok_or("native Countdown requires checked method")?;
        if method.owner.as_deref() != Some(COUNTDOWN)
            || method.owner_arity != 0
            || method.name != name.text
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
        {
            return Err("native Countdown requires its bundled methods".into());
        }
        let operation = match name.text.as_str() {
            "WaitAsync"
                if args.is_empty()
                    && method.params.is_empty()
                    && method.ret == Type::own(TASK)
                    && self.checked(value)? == &Type::own(TASK) =>
            {
                CountdownCall::Wait
            }
            "Signal"
                if method.params == [Type::I32]
                    && method.ret == Type::Bool
                    && self.checked(value)? == &Type::Bool =>
            {
                CountdownCall::Signal(self.countdown_amount(args)?)
            }
            "AddCount"
                if method.params == [Type::I32]
                    && method.ret == Type::Void
                    && self.checked(value)? == &Type::Void =>
            {
                CountdownCall::Add(self.countdown_amount(args)?)
            }
            _ => return Err("native Countdown supports WaitAsync, Signal and AddCount".into()),
        };
        Ok(Some((receiver, operation)))
    }

    fn countdown_amount(&self, args: &[Arg]) -> Result<String> {
        match args {
            [] => Ok("1i32".into()),
            [count] => self.countdown_count(count),
            _ => Err("native Countdown requires one count".into()),
        }
    }

    pub(super) fn countdown_await(&self, value: &Expr) -> Result<Option<String>> {
        Ok(match self.countdown_call(value)? {
            Some((receiver, CountdownCall::Wait)) => Some(format!("{receiver}.await_set().await?")),
            _ => None,
        })
    }

    pub(super) fn countdown_task(&self, value: &Expr) -> Result<Option<String>> {
        Ok(match self.countdown_call(value)? {
            Some((receiver, CountdownCall::Wait)) => Some(format!("{receiver}.wait_async()")),
            _ => None,
        })
    }

    pub(super) fn countdown_scalar(&self, value: &Expr) -> Result<Option<String>> {
        if let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
            && let Some(receiver) = self.countdown_receiver(expr)?
        {
            return match (name.text.as_str(), self.checked(value)?) {
                ("CurrentCount", Type::I32) => Ok(Some(format!("{receiver}.current_count()"))),
                ("IsSet", Type::Bool) => Ok(Some(format!("{receiver}.is_set()"))),
                _ => Err("native Countdown requires its exact properties".into()),
            };
        }
        Ok(match self.countdown_call(value)? {
            Some((receiver, CountdownCall::Signal(count))) => {
                Some(format!("({receiver}.signal({count})?)"))
            }
            _ => None,
        })
    }

    pub(super) fn countdown_statement(&self, statement: &Stmt, code: &mut String) -> Result<bool> {
        use std::fmt::Write as _;
        if let Stmt::Expr(value) = statement {
            let operation = match self.countdown_call(value)? {
                Some((receiver, CountdownCall::Signal(count))) => {
                    format!("let _ = {receiver}.signal({count})?;")
                }
                Some((receiver, CountdownCall::Add(count))) => {
                    format!("{receiver}.add_count({count})?;")
                }
                _ => return Ok(false),
            };
            let _ = writeln!(code, "{operation}");
            return Ok(true);
        }
        Ok(false)
    }
}

enum CountdownCall {
    Wait,
    Signal(String),
    Add(String),
}
