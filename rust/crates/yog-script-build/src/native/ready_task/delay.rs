//! Checked, unobserved Task.Delay intrinsic fusion.

use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind},
};
use yog_script_ids::{
    members::DELAY,
    system::{CANCELLATION_TOKEN, TASK},
    units::{SECOND_SUFFIXES, SECONDS},
};

use super::{ReadyBody, Result, emit};

pub(super) struct DelayPlan {
    pub nanos: u64,
    pub token: Option<String>,
}

impl ReadyBody<'_> {
    /// The unobserved, immediately awaited delay can be fused into the
    /// enclosing frame; there is no independently visible child Task.
    pub(super) fn delay_plan(&self, value: &Expr) -> Result<DelayPlan> {
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native await statement requires a literal Task.Delay".into());
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("native await statement requires a literal Task.Delay".into());
        };
        let (arg, cancellation) = match args.as_slice() {
            [arg] => (arg, None),
            [arg, token] => (arg, Some(token)),
            _ => {
                return Err(
                    "native await requires a literal Seconds delay and optional token".into(),
                );
            }
        };
        let seconds = Type::Unit(SECONDS.to_owned());
        let task = Type::Own(TASK.to_owned(), Vec::new());
        let token_type = Type::Own(CANCELLATION_TOKEN.to_owned(), Vec::new());
        let expected = if cancellation.is_some() {
            vec![seconds.clone(), token_type.clone()]
        } else {
            vec![seconds.clone()]
        };
        let method = self
            .types
            .method(value)
            .ok_or("native delay requires resolved Task.Delay")?;
        if name.text != DELAY
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == TASK)
            || self.types.is_local(expr)
            || method.owner.as_deref() != Some(TASK)
            || method.owner_arity != 0
            || method.name != DELAY
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || method.params != expected
            || method.ret != task
            || self.checked(value)? != &task
            || self.checked(&arg.value)? != &seconds
            || arg.pass.is_some()
            || arg.name.is_some()
        {
            return Err(
                "native await requires the bundled Task.Delay(Seconds[, CancellationToken])".into(),
            );
        }
        if !self.runtime_linked {
            return Err(
                "native await of Task.Delay requires explicit runtime-linked generation (--runtime)".into(),
            );
        }
        let token = cancellation
            .map(|token| self.delay_token(token, &token_type))
            .transpose()?;
        Ok(DelayPlan {
            nanos: literal_nanos(&arg.value)?,
            token,
        })
    }

    fn delay_token(&self, token: &Arg, token_type: &Type) -> Result<String> {
        let ExprKind::Ident(name) = &token.value.kind else {
            return Err("native cancellable delay requires an ordinary token parameter".into());
        };
        if !self.types.library_cancellation_token()
            || !self.cancellation_inputs.contains(name)
            || !self.types.is_local(&token.value)
            || self.checked(&token.value)? != token_type
            || token.pass.is_some()
            || token.name.is_some()
        {
            return Err("native cancellable delay requires the bundled token parameter".into());
        }
        emit::ident("v", name)
    }
}

/// Convert the checked source's literal once, matching JVM timer rounding.
fn literal_nanos(arg: &Expr) -> Result<u64> {
    let ExprKind::Unit { value, unit } = &arg.kind else {
        return Err("native delay requires a positive literal Seconds argument".into());
    };
    let factor = SECOND_SUFFIXES
        .iter()
        .find(|(suffix, _)| suffix == unit)
        .map(|(_, factor)| *factor)
        .ok_or("unknown seconds unit")?;
    let nanos = value
        .parse::<f64>()
        .map_err(|_| "invalid seconds literal")?
        * factor
        * 1e9;
    // Match JVM Math.round for the accepted, strictly positive domain.
    let rounded = nanos.round();
    if !(rounded >= 1.0 && rounded < i64::MAX as f64) {
        return Err(
            "native delay requires a finite positive duration representable in JVM nanoseconds"
                .into(),
        );
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(rounded as u64)
}
