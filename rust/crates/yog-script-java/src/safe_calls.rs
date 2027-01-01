//! `on?.M(args)`, as C#'s: `on` computed once, `M` called (its arguments
//! computed) only when it isn't `null`, the call's value `null` then. In a
//! machine whose arguments await: the call a state of its own, jumped past
//! for `null`.

use yog_script_analyze::Type;
use yog_script_analyze::ast::{Arg, Expr};
use yog_script_ids::java::{IF, NULL, VAR};

use crate::Gen;

impl Gen<'_> {
    pub(crate) fn safe_call(&mut self, e: &Expr, on: &Expr, name: &str, args: &[Arg]) -> String {
        let target = self.expr(on);
        let on_type = self.types.of(on).cloned();
        let gives = self.types.of(e).is_some_and(|t| *t != Type::Void);
        let held = if self.machine.is_some() {
            self.field_of_type(on_type.as_ref(), &target)
        } else {
            let t = self.temp();
            self.code.line(format!("{VAR} {t} = {target};"));
            t
        };
        if self.machine.is_some() && args.iter().any(|a| crate::machine::awaits(&a.value)) {
            return self.optional_access_split(e, &held, gives, |g| {
                g.giving_back(e, |g| {
                    let a = g.call_args(e, args);
                    g.method_call_on(e, on, held.clone(), name, &a)
                })
            });
        }
        if args.iter().any(|a| crate::switch::hoists(&a.value)) {
            let call = |g: &mut Self| {
                g.giving_back(e, |g| {
                    let a = g.call_args(e, args);
                    g.method_call_on(e, on, held.clone(), name, &a)
                })
            };
            if gives {
                return self.branch_value(e, &format!("{held} != {NULL}"), call, |_| NULL.into());
            }
            self.code.open(format!("{IF} ({held} != {NULL})"));
            let v = call(self);
            if !v.is_empty() {
                self.code.line(format!("{v};"));
            }
            self.code.close("");
            return String::new();
        }
        let a = self.call_args(e, args);
        let call = self.method_call_on(e, on, held.clone(), name, &a);
        if gives {
            format!("({held} == {NULL} ? {NULL} : {call})")
        } else {
            self.code.line(format!("{IF} ({held} != {NULL}) {call};"));
            String::new()
        }
    }

    /// Conditional access with suspension: one receiver, one guarded
    /// execution path and one result field, for both calls and indexers.
    pub(crate) fn optional_access_split(
        &mut self,
        e: &Expr,
        held: &str,
        gives: bool,
        read: impl FnOnce(&mut Self) -> String,
    ) -> String {
        let value = gives.then(|| self.branch_field(e));
        let past = self.new_state();
        let skipped = match &value {
            Some(v) => format!("{{ {v} = {NULL}; {} }}", Self::jump(past)),
            None => Self::jump(past),
        };
        self.code.line(format!("{IF} ({held} == {NULL}) {skipped}"));
        let result = read(self);
        if let Some(v) = &value {
            self.code.line(format!("{v} = {result};"));
        } else if !result.is_empty() {
            self.code.line(format!("{result};"));
        }
        self.state_starts(past);
        value.unwrap_or_default()
    }
}
