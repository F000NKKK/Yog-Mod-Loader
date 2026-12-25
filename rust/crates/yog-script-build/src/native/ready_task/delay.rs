//! Resolved Task.Delay, fused or materialized without changing its overload.

use yog_script_analyze::{
    Type, Types,
    ast::{self, Arg, Expr, ExprKind, TypeKind, UnOp},
};
use yog_script_ids::{
    members::DELAY,
    system::{CANCELLATION_TOKEN, TASK, TIME_SPAN},
    units::{SECOND_SUFFIXES, SECONDS},
};

use super::{ReadyBody, Result, emit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DelayInput {
    Seconds,
    TimeSpan,
}

impl DelayInput {
    pub fn from_source(ty: &ast::Type) -> Option<Self> {
        let TypeKind::Path { path, args } = &ty.kind else {
            return None;
        };
        if path.len() != 1 || !args.is_empty() {
            return None;
        }
        match path[0].text.as_str() {
            SECONDS => Some(Self::Seconds),
            TIME_SPAN => Some(Self::TimeSpan),
            _ => None,
        }
    }

    pub fn bundled(self, types: &Types) -> bool {
        self == Self::Seconds || types.library_time_span()
    }

    pub fn rust_type(self) -> &'static str {
        match self {
            Self::Seconds => "f64",
            Self::TimeSpan => "::yog_script_runtime::TimeSpan",
        }
    }

    fn checked_type(self) -> Type {
        match self {
            Self::Seconds => Type::Unit(SECONDS.into()),
            Self::TimeSpan => Type::own(TIME_SPAN),
        }
    }
}

enum DurationPlan {
    Nanos(u64),
    Dynamic(DelayInput, String),
}

pub(super) struct DelayPlan {
    duration: DurationPlan,
    token: Option<String>,
}

impl DelayPlan {
    pub fn render(self) -> String {
        let call = self.call("await");
        format!("{call}.await?;")
    }

    fn validates_at_call(&self) -> bool {
        self.token.is_some() && matches!(self.duration, DurationPlan::Dynamic(..))
    }

    fn materialized(self) -> String {
        let fallible = self.validates_at_call();
        let mut call = self.call("start");
        if fallible {
            call.push('?');
        }
        call
    }

    fn call(self, operation: &str) -> String {
        let (suffix, argument) = match self.duration {
            DurationPlan::Nanos(nanos) => (
                "delay",
                format!("::std::time::Duration::from_nanos({nanos})"),
            ),
            DurationPlan::Dynamic(DelayInput::Seconds, value) => ("seconds", value),
            DurationPlan::Dynamic(DelayInput::TimeSpan, value) => ("time_span", value),
        };
        let (prefix, token) = self.token.map_or(("", String::new()), |token| {
            ("cancellable_", format!(", &{token}"))
        });
        format!("::yog_script_runtime::Task::<()>::{operation}_{prefix}{suffix}({argument}{token})")
    }
}

impl ReadyBody<'_> {
    /// A locally saved delay must start at its call, not its first await.
    /// Its own timer handle keeps running if the enclosing method returns.
    pub(super) fn delay_task(&mut self, value: &Expr) -> Result<Option<String>> {
        let Some(method) = self.types.method(value) else {
            return Ok(None);
        };
        if method.owner.as_deref() != Some(TASK) || method.name != DELAY {
            return Ok(None);
        }
        let plan = self.delay_plan(value)?;
        self.timers = true;
        self.checks_failure |= plan.validates_at_call();
        Ok(Some(plan.materialized()))
    }

    /// The unobserved, immediately awaited delay can be fused into the
    /// enclosing frame; there is no independently visible child Task.
    pub(super) fn delay_plan(&self, value: &Expr) -> Result<DelayPlan> {
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native await statement requires Task.Delay".into());
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("native await statement requires Task.Delay".into());
        };
        let (arg, cancellation) = match args.as_slice() {
            [arg] => (arg, None),
            [arg, token] => (arg, Some(token)),
            _ => return Err("native await requires a duration and optional token".into()),
        };
        let input = match self.checked(&arg.value)? {
            ty if ty == &DelayInput::Seconds.checked_type() => DelayInput::Seconds,
            ty if ty == &DelayInput::TimeSpan.checked_type() && self.types.library_time_span() => {
                DelayInput::TimeSpan
            }
            _ => return Err("native delay requires bundled Seconds or TimeSpan".into()),
        };
        let token_type = Type::own(CANCELLATION_TOKEN);
        let mut expected = vec![input.checked_type()];
        if cancellation.is_some() {
            expected.push(token_type.clone());
        }
        let task = Type::own(TASK);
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
            || arg.pass.is_some()
            || arg.name.is_some()
        {
            return Err("native await requires the bundled Task.Delay overload".into());
        }
        if !self.runtime_linked {
            return Err("native await of Task.Delay requires explicit runtime-linked generation (--runtime)".into());
        }
        let token = cancellation
            .map(|token| self.delay_token(token, &token_type))
            .transpose()?;
        let duration = self.delay_duration(&arg.value, input)?;
        Ok(DelayPlan { duration, token })
    }

    fn delay_duration(&self, value: &Expr, input: DelayInput) -> Result<DurationPlan> {
        if let ExprKind::Ident(name) = &value.kind
            && self.types.is_local(value)
            && self.delay_inputs.get(name) == Some(&input)
        {
            return Ok(DurationPlan::Dynamic(input, emit::ident("v", name)?));
        }
        if input == DelayInput::Seconds {
            let seconds = literal_seconds(value)?;
            let nanos = seconds * 1e9;
            // Keep the validated literal fast path, including exactly zero.
            if (0.0..9_223_372_036_854_775_808.0).contains(&nanos) {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "validated JVM nanosecond rounding"
                )]
                return Ok(DurationPlan::Nanos(nanos.round() as u64));
            }
            // Invalid or extreme values are handled by the same runtime
            // overload as dynamic inputs (cancellable validation differs).
            if seconds.is_finite() {
                return Ok(DurationPlan::Dynamic(input, format!("{seconds:?}f64")));
            }
        }
        Err("native delay requires a literal Seconds or ordinary duration parameter".into())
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

fn literal_seconds(arg: &Expr) -> Result<f64> {
    match &arg.kind {
        ExprKind::Unit { value, unit } => {
            let factor = SECOND_SUFFIXES
                .iter()
                .find(|(suffix, _)| suffix == unit)
                .map(|(_, factor)| *factor)
                .ok_or("unknown seconds unit")?;
            Ok(value
                .parse::<f64>()
                .map_err(|_| "invalid seconds literal")?
                * factor)
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => Ok(-literal_seconds(expr)?),
        _ => Err("native delay requires a checked Seconds literal or duration parameter".into()),
    }
}
