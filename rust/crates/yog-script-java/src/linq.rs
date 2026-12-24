//! JVM rendering of the checked array query plan; no language decisions here.
use super::Gen;
use yog_script_analyze::{
    PrimitiveLinqOperation, SequenceStorage,
    ast::{Arg, Expr},
};

impl Gen<'_> {
    pub(crate) fn array_linq(
        &mut self,
        call: &Expr,
        callee: &Expr,
        args: &[Arg],
    ) -> Option<String> {
        let plan = self.types.primitive_linq(call, callee, args)?;
        if plan.storage != SequenceStorage::Array {
            return None;
        }
        let used = self.types.method(call)?;
        // A source type hiding the runtime owner also disables this substitution.
        if self.index.place(used.owner.as_deref()?, 0) != "dev.yog.script.linq.Enumerable" {
            return None;
        }
        let source = self.raw_linq_array(plan.source);
        Some(match plan.operation {
            PrimitiveLinqOperation::Count => format!("({source}).length"),
            PrimitiveLinqOperation::LongCount => format!("((long) ({source}).length)"),
            PrimitiveLinqOperation::Any => format!("(({source}).length != 0)"),
            PrimitiveLinqOperation::ToArray => format!("({source}).clone()"),
            PrimitiveLinqOperation::SequenceEqual(other, SequenceStorage::Array) => {
                let right = self.raw_linq_array(other);
                // The old array view rejects null. Arrays.equals alone would accept it.
                format!(
                    "java.util.Arrays.equals(java.util.Objects.requireNonNull({source}), java.util.Objects.requireNonNull({right}))"
                )
            }
            PrimitiveLinqOperation::SequenceEqual(_, _) => return None,
        })
    }
}
