//! Owned authored completion sources and their separately observable tasks.

use std::fmt::Write;

use yog_script_analyze::{
    Type,
    ast::{Expr, ExprKind, Stmt},
};
use yog_script_ids::system::{TASK, TASK_COMPLETION_SOURCE};

use super::{ReadyBody, Result, emit, task_scalar};

impl ReadyBody<'_> {
    pub(super) fn completion_source_local(&self, value: &Expr) -> Result<Option<String>> {
        let Type::Own(owner, items) = self.checked(value)? else {
            return Ok(None);
        };
        if owner != TASK_COMPLETION_SOURCE {
            return Ok(None);
        }
        let ExprKind::New {
            ty: Some(_),
            args: Some(args),
            init,
            items: initializers,
        } = &value.kind
        else {
            return Err("native completion source requires an owned constructor local".into());
        };
        if !self.runtime_linked
            || !self.types.library_completion_sources()
            || !args.is_empty()
            || !init.is_empty()
            || !initializers.is_empty()
            || self.types.constructor(value) != Some(0)
        {
            return Err("native completion source requires the bundled parameterless constructor (--runtime)".into());
        }
        let item = match items.as_slice() {
            [] => "()",
            [item] => task_scalar(item)?,
            _ => return Err("native completion source needs a scalar or void result".into()),
        };
        Ok(Some(format!(
            "::yog_script_runtime::ScriptCompletionSource::<{item}>::new()"
        )))
    }

    fn completion_receiver<'a>(&'a self, value: &'a Expr) -> Result<Option<(String, &'a [Type])>> {
        let ExprKind::Ident(name) = &value.kind else {
            return Ok(None);
        };
        if !self.completion_sources.contains(name) {
            return Ok(None);
        }
        let Type::Own(owner, items) = self.checked(value)? else {
            return Err("native completion source must be a checked owned local".into());
        };
        if !self.runtime_linked
            || !self.types.library_completion_sources()
            || !self.types.is_local(value)
            || owner != TASK_COMPLETION_SOURCE
            || items.len() > 1
            || items.iter().any(|item| task_scalar(item).is_err())
        {
            return Err("native completion source must have the bundled type".into());
        }
        Ok(Some((emit::ident("v", name)?, items)))
    }

    pub(super) fn completion_task(&self, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
        else {
            return Ok(None);
        };
        if name.text != TASK {
            return Ok(None);
        }
        let Some((source, items)) = self.completion_receiver(expr)? else {
            return Ok(None);
        };
        if self.checked(value)? != &Type::Own(TASK.to_owned(), items.to_vec()) {
            return Err("native completion source requires its exact bundled Task property".into());
        }
        Ok(Some(format!("{source}.task()")))
    }

    fn completion_call(&self, value: &Expr) -> Result<Option<(String, bool)>> {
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
        let Some((source, items)) = self.completion_receiver(expr)? else {
            return Ok(None);
        };
        let (operation, result_args, fallible) = match name.text.as_str() {
            "SetResult" => ("set_result", true, true),
            "TrySetResult" => ("try_set_result", true, false),
            "SetCanceled" => ("cancel", false, true),
            "TrySetCanceled" => ("try_cancel", false, false),
            _ => return Err("unsupported native completion source operation".into()),
        };
        let method = self
            .types
            .method(value)
            .ok_or("native completion source requires a resolved method")?;
        let expected = if fallible { Type::Void } else { Type::Bool };
        let arity = if result_args { items.len() } else { 0 };
        if method.owner.as_deref() != Some(TASK_COMPLETION_SOURCE)
            || method.owner_arity != items.len()
            || method.name != name.text
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || method.ret != expected
            || self.checked(value)? != &expected
            || args.len() != arity
            || args
                .iter()
                .any(|arg| arg.name.is_some() || arg.pass.is_some())
        {
            return Err("native completion source requires the exact bundled method".into());
        }
        let argument = match args.as_slice() {
            [arg] if self.checked(&arg.value)? == &items[0] => self.scalar(&arg.value)?,
            [] if result_args => "()".into(),
            [] => String::new(),
            _ => return Err("native completion source requires an exact scalar result".into()),
        };
        Ok(Some((
            format!("{source}.{operation}({argument})"),
            fallible,
        )))
    }

    pub(super) fn completion_scalar(&self, value: &Expr) -> Result<Option<String>> {
        match self.completion_call(value)? {
            Some((code, false)) => Ok(Some(code)),
            Some(_) => {
                Err("native completion source void operation cannot be used as a scalar".into())
            }
            None => Ok(None),
        }
    }

    pub(super) fn completion_statement(
        &mut self,
        statement: &Stmt,
        code: &mut String,
    ) -> Result<bool> {
        let Stmt::Expr(value) = statement else {
            return Ok(false);
        };
        let Some((operation, fallible)) = self.completion_call(value)? else {
            return Ok(false);
        };
        if fallible {
            self.checks_failure = true;
            let _ = writeln!(code, "{operation}?;");
        } else {
            let _ = writeln!(code, "let _ = {operation};");
        }
        Ok(true)
    }
}
