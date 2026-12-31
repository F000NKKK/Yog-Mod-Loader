//! Checked native System.Threading.Signal operations. Aliases share the runtime event.
use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind, Stmt, Type as SourceType, TypeKind},
};
use yog_script_ids::system::{SIGNAL, TASK};

use super::{ReadyBody, Result, emit};

pub(super) fn is_type(ty: &SourceType) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == SIGNAL && args.is_empty())
}

impl ReadyBody<'_> {
    fn signal_receiver(&self, value: &Expr) -> Result<Option<String>> {
        let ExprKind::Ident(name) = &value.kind else {
            return Ok(None);
        };
        if !self.signals.contains(name) {
            return Ok(None);
        }
        if !self.runtime_linked
            || !self.types.library_signal()
            || !self.types.is_local(value)
            || self.checked(value)? != &Type::own(SIGNAL)
            || self.types.conversion(value).is_some()
            || self.types.recast(value).is_some()
            || self.types.operator(value).is_some()
        {
            return Err("native Signal requires its exact bundled local".into());
        }
        Ok(Some(emit::ident("v", name)?))
    }

    pub(super) fn signal_argument(&self, value: &Expr) -> Result<String> {
        let receiver = self
            .signal_receiver(value)?
            .ok_or("native async call requires a checked Signal handle")?;
        Ok(format!("{receiver}.clone()"))
    }

    pub(super) fn signal_local(&self, value: &Expr) -> Result<Option<String>> {
        if let Some(receiver) = self.signal_receiver(value)? {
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
            || !self.types.library_signal()
            || self.checked(value)? != &Type::own(SIGNAL)
            || !init.is_empty()
            || !items.is_empty()
        {
            return Err("native Signal requires bundled constructor and runtime linking".into());
        }
        let (initial, automatic) = match args.as_deref().unwrap_or_default() {
            [] => ("false".into(), "false".into()),
            [initial] => (self.signal_flag(initial)?, "false".into()),
            [initial, automatic] => (self.signal_flag(initial)?, self.signal_flag(automatic)?),
            _ => return Err("native Signal requires exact flag arguments".into()),
        };
        Ok(Some(format!(
            "::yog_script_runtime::Signal::new({initial}, if {automatic} {{ ::yog_script_runtime::SignalReset::Automatic }} else {{ ::yog_script_runtime::SignalReset::Manual }})"
        )))
    }

    fn signal_flag(&self, arg: &Arg) -> Result<String> {
        if arg.pass.is_some()
            || arg.name.is_some()
            || self.checked(&arg.value)? != &Type::Bool
            || self.types.conversion(&arg.value).is_some()
            || self.types.recast(&arg.value).is_some()
        {
            return Err("native Signal requires an exact bool argument".into());
        }
        self.copy_expression(&arg.value)
    }

    fn signal_call(&self, value: &Expr) -> Result<Option<(String, SignalCall)>> {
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
        let Some(receiver) = self.signal_receiver(expr)? else {
            return Ok(None);
        };
        let method = self
            .types
            .method(value)
            .ok_or("native Signal requires checked method")?;
        if method.owner.as_deref() != Some(SIGNAL)
            || method.owner_arity != 0
            || method.name != name.text
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || !method.params.is_empty()
            || !args.is_empty()
            || self.checked(value)? != &method.ret
        {
            return Err("native Signal requires its exact non-blocking bundled methods".into());
        }
        let operation = match (name.text.as_str(), &method.ret) {
            ("WaitAsync", result) if result == &Type::own(TASK) => SignalCall::Wait,
            ("Set", Type::Void) => SignalCall::Set,
            ("Reset", Type::Void) => SignalCall::Reset,
            _ => return Err("native Signal supports WaitAsync, Set and Reset".into()),
        };
        Ok(Some((receiver, operation)))
    }

    pub(super) fn signal_await(&self, value: &Expr) -> Result<Option<String>> {
        Ok(match self.signal_call(value)? {
            Some((receiver, SignalCall::Wait)) => Some(format!("{receiver}.await_set().await?")),
            _ => None,
        })
    }

    pub(super) fn signal_task(&self, value: &Expr) -> Result<Option<String>> {
        Ok(match self.signal_call(value)? {
            Some((receiver, SignalCall::Wait)) => Some(format!("{receiver}.wait_async()")),
            _ => None,
        })
    }

    pub(super) fn signal_scalar(&self, value: &Expr) -> Result<Option<String>> {
        if let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
            && name.text == "IsSet"
            && let Some(receiver) = self.signal_receiver(expr)?
        {
            if self.checked(value)? != &Type::Bool {
                return Err("native Signal requires its exact flag property".into());
            }
            return Ok(Some(format!("{receiver}.is_set()")));
        }
        Ok(None)
    }

    pub(super) fn signal_statement(&self, statement: &Stmt, code: &mut String) -> Result<bool> {
        use std::fmt::Write as _;
        if let Stmt::Expr(value) = statement {
            let operation = match self.signal_call(value)? {
                Some((receiver, SignalCall::Set)) => format!("{receiver}.set()"),
                Some((receiver, SignalCall::Reset)) => format!("{receiver}.reset()"),
                _ => return Ok(false),
            };
            let _ = writeln!(code, "{operation};");
            return Ok(true);
        }
        Ok(false)
    }
}

enum SignalCall {
    Wait,
    Set,
    Reset,
}
