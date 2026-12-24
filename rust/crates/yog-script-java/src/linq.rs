//! JVM rendering of the checked array query plan; no language decisions here.
use super::Gen;
use yog_script_analyze::{
    ArrayLinqOperation,
    ast::{Arg, Expr},
};

impl Gen<'_> {
    pub(crate) fn array_linq(
        &mut self,
        call: &Expr,
        callee: &Expr,
        args: &[Arg],
    ) -> Option<String> {
        let plan = self.types.array_linq(call, callee, args)?;
        let used = self.types.method(call)?;
        // A source type hiding the runtime owner also disables this substitution.
        if self.index.place(used.owner.as_deref()?, 0) != "dev.yog.script.linq.Enumerable" {
            return None;
        }
        let source = self.raw_linq_array(plan.source);
        Some(match plan.operation {
            ArrayLinqOperation::Count => format!("({source}).length"),
            ArrayLinqOperation::LongCount => format!("((long) ({source}).length)"),
            ArrayLinqOperation::Any => format!("(({source}).length != 0)"),
            ArrayLinqOperation::SequenceEqual(other) => {
                let right = self.raw_linq_array(other);
                // The old array view rejects null. Arrays.equals alone would accept it.
                format!(
                    "java.util.Arrays.equals(java.util.Objects.requireNonNull({source}), java.util.Objects.requireNonNull({right}))"
                )
            }
        })
    }
}
