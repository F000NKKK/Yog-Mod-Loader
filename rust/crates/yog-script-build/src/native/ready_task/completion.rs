//! Owned authored completion sources and their separately observable tasks.

use std::fmt::Write;

use yog_script_analyze::{
    MethodUse, Type,
    ast::{Arg, Expr, ExprKind, Stmt, StrSeg},
};
use yog_script_ids::system::{ERROR, TASK, TASK_COMPLETION_SOURCE};

use super::{ReadyBody, Result, emit};

#[derive(Clone, Copy)]
enum CompletionArgument {
    Result,
    Cancellation,
    Error,
}

/// Exact bundled method signature and corresponding runtime operation.
struct CompletionOperation {
    rust_name: &'static str,
    argument: CompletionArgument,
    fallible: bool,
}

impl CompletionOperation {
    fn resolve(name: &str) -> Result<Self> {
        use CompletionArgument::{Cancellation, Error, Result as Value};
        let (rust_name, argument, fallible) = match name {
            "SetResult" => ("set_result", Value, true),
            "TrySetResult" => ("try_set_result", Value, false),
            "SetCanceled" => ("cancel", Cancellation, true),
            "TrySetCanceled" => ("try_cancel", Cancellation, false),
            "SetException" => ("set_exception", Error, true),
            "TrySetException" => ("try_set_exception", Error, false),
            _ => return Err("unsupported native completion source operation".into()),
        };
        Ok(Self {
            rust_name,
            argument,
            fallible,
        })
    }

    fn validate(
        &self,
        method: &MethodUse,
        items: &[Type],
        args: &[Arg],
        actual: &Type,
    ) -> Result<()> {
        let expected = if self.fallible {
            Type::Void
        } else {
            Type::Bool
        };
        let arguments = match self.argument {
            CompletionArgument::Result => items.to_vec(),
            CompletionArgument::Cancellation => Vec::new(),
            CompletionArgument::Error => vec![Type::own(ERROR)],
        };
        if method.owner.as_deref() != Some(TASK_COMPLETION_SOURCE)
            || method.owner_arity != items.len()
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || method.ret != expected
            || actual != &expected
            || method.taken != arguments
            || args.len() != arguments.len()
            || args
                .iter()
                .any(|arg| arg.name.is_some() || arg.pass.is_some())
        {
            return Err("native completion source requires the exact bundled method".into());
        }
        Ok(())
    }
}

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
            return Err(
                "native completion source requires the bundled parameterless constructor".into(),
            );
        }
        let item = match items.as_slice() {
            [] => "()".to_owned(),
            [item] => self.value_type(item)?,
            _ => return Err("native completion source needs a copy value or void result".into()),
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
            || items.iter().any(|item| self.value_type(item).is_err())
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
        let operation = CompletionOperation::resolve(&name.text)?;
        let method = self
            .types
            .method(value)
            .ok_or("native completion source requires a resolved method")?;
        if method.name != name.text {
            return Err("native completion source requires the exact bundled method".into());
        }
        operation.validate(method, items, args, self.checked(value)?)?;
        let argument = match (operation.argument, args.as_slice()) {
            (CompletionArgument::Error, [arg]) => self.completion_error(&arg.value)?,
            (CompletionArgument::Result, [arg]) if self.checked(&arg.value)? == &items[0] => {
                self.copy_expression(&arg.value)?
            }
            (CompletionArgument::Result, []) => "()".into(),
            (CompletionArgument::Cancellation, []) => String::new(),
            _ => return Err("native completion source requires an exact argument".into()),
        };
        Ok(Some((
            format!("{source}.{}({argument})", operation.rust_name),
            operation.fallible,
        )))
    }

    pub(super) fn completion_error_local(&self, value: &Expr) -> Result<Option<String>> {
        if self.checked(value)? != &Type::own(ERROR) {
            return Ok(None);
        }
        if !self.runtime_linked || !self.types.library_error() {
            return Err("native Error local requires the bundled type".into());
        }
        self.completion_error(value).map(Some)
    }

    /// The restricted Error representation carries only an immutable message,
    /// never a user constructor or an observable object identity.
    fn completion_error(&self, value: &Expr) -> Result<String> {
        if !self.types.library_error() || self.checked(value)? != &Type::own(ERROR) {
            return Err("native completion source requires bundled Error".into());
        }
        if let ExprKind::Ident(name) = &value.kind
            && self.completion_errors.contains(name)
            && self.types.is_local(value)
        {
            return emit::ident("v", name);
        }
        let unsupported = "native completion source requires a bundled Error with a literal or owned string parameter";
        let ExprKind::New {
            ty: Some(_),
            args: Some(args),
            init,
            items,
        } = &value.kind
        else {
            return Err(unsupported.into());
        };
        let [arg] = args.as_slice() else {
            return Err(unsupported.into());
        };
        if self.types.constructor(value) != Some(0)
            || !init.is_empty()
            || !items.is_empty()
            || arg.name.is_some()
            || arg.pass.is_some()
            || self.checked(&arg.value)? != &Type::String
        {
            return Err(unsupported.into());
        }
        self.completion_message(&arg.value)
    }

    fn completion_message(&self, value: &Expr) -> Result<String> {
        let unsupported = "native fault message requires a literal or owned string parameter";
        if let ExprKind::Ident(name) = &value.kind
            && self.message_inputs.contains(name)
            && self.types.is_local(value)
        {
            return Ok(format!("{}.as_str()", emit::ident("v", name)?));
        }
        let message = match &value.kind {
            ExprKind::RawStr(text) => text.clone(),
            ExprKind::Str(segments) => {
                let mut text = String::new();
                for segment in segments {
                    let StrSeg::Text(part) = segment else {
                        return Err(unsupported.into());
                    };
                    text.push_str(part);
                }
                text
            }
            _ => return Err(unsupported.into()),
        };
        Ok(format!("{message:?}"))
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
