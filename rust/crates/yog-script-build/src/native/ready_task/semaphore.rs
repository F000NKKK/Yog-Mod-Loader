//! Exact checked native System.Threading.Semaphore calls. Waiting is eager
//! and materialized as the existing runtime Task; no new executor or frame.
use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind, Stmt, Type as SourceType, TypeKind},
};
use yog_script_ids::system::{CANCELLATION_TOKEN, SEMAPHORE, TASK};

use super::{ReadyBody, Result, emit};

pub(super) fn is_type(ty: &SourceType) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == SEMAPHORE && args.is_empty())
}

impl ReadyBody<'_> {
    fn semaphore_receiver(&self, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Ident(name) = &value.kind else {
            return Ok(None);
        };
        if !self.semaphores.contains(name) {
            return Ok(None);
        }
        if !self.runtime_linked
            || !self.types.library_semaphore()
            || !self.types.is_local(value)
            || self.checked(value)? != &Type::own(SEMAPHORE)
        {
            return Err("native Semaphore requires its exact bundled local".into());
        }
        Ok(Some(emit::ident("v", name)?))
    }

    /// Forward an exact bundled local while keeping the caller's permit
    /// authority available after the child task suspends.
    pub(super) fn semaphore_argument(&self, value: &Expr) -> Result<String> {
        let receiver = self
            .semaphore_receiver(value)?
            .ok_or("native async call requires a checked Semaphore handle")?;
        Ok(format!("{receiver}.clone()"))
    }

    pub(super) fn semaphore_local(&self, value: &Expr) -> Result<Option<String>> {
        // An exact immutable alias shares permit authority, just as a
        // forwarded parameter does. No mutable or converted handle is inferred.
        if matches!(value.kind, ExprKind::Ident(_))
            && self.types.conversion(value).is_none()
            && self.types.recast(value).is_none()
            && self.types.operator(value).is_none()
            && let Some(receiver) = self.semaphore_receiver(value)?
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
            || !self.types.library_semaphore()
            || self.checked(value)? != &Type::own(SEMAPHORE)
            || !init.is_empty()
            || !items.is_empty()
        {
            return Err("native Semaphore requires bundled constructor and runtime linking".into());
        }
        let args = args.as_deref().unwrap_or_default();
        let [initial, rest @ ..] = args else {
            return Err("native Semaphore needs an initial count".into());
        };
        let maximum = match rest {
            [] => "i32::MAX".to_owned(),
            [maximum] => self.semaphore_count(maximum)?,
            _ => return Err("native Semaphore requires exact count arguments".into()),
        };
        Ok(Some(format!(
            "::yog_script_runtime::Semaphore::new({}, {maximum})?",
            self.semaphore_count(initial)?
        )))
    }

    fn semaphore_count(&self, arg: &Arg) -> Result<String> {
        if arg.pass.is_some() || arg.name.is_some() || self.checked(&arg.value)? != &Type::I32 {
            return Err("native Semaphore requires an exact i32 argument".into());
        }
        self.copy_expression(&arg.value)
    }

    fn semaphore_call(&self, value: &Expr) -> Result<Option<(String, SemaphoreCall)>> {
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
        let Some(receiver) = self.semaphore_receiver(expr)? else {
            return Ok(None);
        };
        let method = self
            .types
            .method(value)
            .ok_or("native Semaphore requires checked method")?;
        if method.owner.as_deref() != Some(SEMAPHORE)
            || method.owner_arity != 0
            || method.name != name.text
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
        {
            return Err("native Semaphore requires its bundled methods".into());
        }
        let operation = match (name.text.as_str(), args.as_slice()) {
            ("WaitAsync", [])
                if method.params.is_empty()
                    && method.ret == Type::own(TASK)
                    && self.checked(value)? == &Type::own(TASK) =>
            {
                SemaphoreCall::Wait(None)
            }
            ("WaitAsync", [token])
                if method.params == [Type::own(CANCELLATION_TOKEN)]
                    && method.ret == Type::own(TASK)
                    && self.checked(value)? == &Type::own(TASK)
                    && token.pass.is_none()
                    && token.name.is_none() =>
            {
                let token = self
                    .token_expression(&token.value)?
                    .ok_or("native Semaphore requires its bundled cancellation token")?;
                SemaphoreCall::Wait(Some(token))
            }
            ("Release", args)
                if method.params == [Type::I32]
                    && method.ret == Type::I32
                    && self.checked(value)? == &Type::I32 =>
            {
                let count = match args {
                    [] => "1i32".into(),
                    [count] => self.semaphore_count(count)?,
                    _ => return Err("native Semaphore release needs one count".into()),
                };
                SemaphoreCall::Release(count)
            }
            _ => return Err("native Semaphore supports WaitAsync and Release".into()),
        };
        Ok(Some((receiver, operation)))
    }

    pub(super) fn semaphore_await(&self, value: &Expr) -> Result<Option<String>> {
        match self.semaphore_call(value)? {
            Some((receiver, SemaphoreCall::Wait(None))) => {
                Ok(Some(format!("{receiver}.acquire().await?")))
            }
            Some((receiver, SemaphoreCall::Wait(Some(token)))) => Ok(Some(format!(
                "{receiver}.acquire_cancellable(&{token}).await?"
            ))),
            _ => Ok(None),
        }
    }

    pub(super) fn semaphore_task(&self, value: &Expr) -> Result<Option<String>> {
        match self.semaphore_call(value)? {
            Some((receiver, SemaphoreCall::Wait(None))) => {
                Ok(Some(format!("{receiver}.wait_async()")))
            }
            Some((receiver, SemaphoreCall::Wait(Some(token)))) => {
                Ok(Some(format!("{receiver}.wait_async_cancellable(&{token})")))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn semaphore_scalar(&self, value: &Expr) -> Result<Option<String>> {
        if let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
            && name.text == "CurrentCount"
            && let Some(receiver) = self.semaphore_receiver(expr)?
        {
            if self.checked(value)? != &Type::I32 {
                return Err("native Semaphore requires its exact count property".into());
            }
            return Ok(Some(format!("{receiver}.current_count()")));
        }
        match self.semaphore_call(value)? {
            Some((receiver, SemaphoreCall::Release(count))) => {
                Ok(Some(format!("({receiver}.release({count})?)")))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn semaphore_statement(&self, statement: &Stmt, code: &mut String) -> Result<bool> {
        use std::fmt::Write as _;
        if let Stmt::Expr(value) = statement
            && let Some(operation) = self.semaphore_scalar(value)?
        {
            let _ = writeln!(code, "let _ = {operation};");
            return Ok(true);
        }
        Ok(false)
    }
}

enum SemaphoreCall {
    Wait(Option<String>),
    Release(String),
}
