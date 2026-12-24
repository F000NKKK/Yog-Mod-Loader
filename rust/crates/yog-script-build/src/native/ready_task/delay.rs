//! Checked, unobserved Task.Delay intrinsic fusion.

use yog_script_analyze::{
    Type,
    ast::{Expr, ExprKind},
};
use yog_script_ids::{
    members::DELAY,
    system::TASK,
    units::{SECOND_SUFFIXES, SECONDS},
};

use super::{ReadyBody, Result};

impl ReadyBody<'_> {
    /// The unobserved, immediately awaited delay can be fused into the
    /// enclosing frame; there is no independently visible child Task.
    pub(super) fn delay_nanos(&self, value: &Expr) -> Result<u64> {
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
        let [arg] = args.as_slice() else {
            return Err(
                "native await requires Task.Delay with one literal Seconds argument".into(),
            );
        };
        let seconds = Type::Unit(SECONDS.to_owned());
        let task = Type::Own(TASK.to_owned(), Vec::new());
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
            || method.params.as_slice() != std::slice::from_ref(&seconds)
            || method.ret != task
            || self.checked(value)? != &task
            || self.checked(&arg.value)? != &seconds
            || arg.pass.is_some()
            || arg.name.is_some()
        {
            return Err("native await requires the bundled Task.Delay(Seconds)".into());
        }
        if !self.runtime_linked {
            return Err(
                "native await of Task.Delay requires explicit runtime-linked generation (--runtime)".into(),
            );
        }
        let ExprKind::Unit { value, unit } = &arg.value.kind else {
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
}
