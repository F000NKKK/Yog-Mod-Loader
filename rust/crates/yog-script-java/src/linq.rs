//! Checked primitive-array LINQ terminals. Keep the sequence contract while
//! allowing the JVM to recognize length and vectorized equality intrinsics.
use super::Gen;
use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind, Pass},
};

impl Gen<'_> {
    pub(crate) fn array_linq(
        &mut self,
        call: &Expr,
        callee: &Expr,
        args: &[Arg],
    ) -> Option<String> {
        let ExprKind::Member {
            expr: source,
            name,
            safe: false,
        } = &callee.kind
        else {
            return None;
        };
        let used = self.types.method(call)?;
        let owner = used.owner.as_deref()?;
        if !used.extension
            || used.owner_arity != 0
            || used.rest_from.is_some()
            || self.index.place(owner, 0) != "dev.yog.script.linq.Enumerable"
        {
            return None;
        }
        let kind = self.primitive_linq_array(source)?;
        if used.type_args.as_slice() != std::slice::from_ref(&kind) {
            return None;
        }
        match (name.text.as_str(), args, &used.ret) {
            ("Count", [], Type::I32) => Some(format!("({}).length", self.raw_linq_array(source))),
            ("LongCount", [], Type::I64) => {
                Some(format!("((long) ({}).length)", self.raw_linq_array(source)))
            }
            ("Any", [], Type::Bool) => {
                Some(format!("(({}).length != 0)", self.raw_linq_array(source)))
            }
            ("SequenceEqual", [other], Type::Bool)
                if other.name.is_none()
                    && matches!(other.pass, None | Some(Pass::In))
                    && self.primitive_linq_array(&other.value) == Some(kind) =>
            {
                let left = self.raw_linq_array(source);
                let right = self.raw_linq_array(&other.value);
                // The old array view rejects null. Arrays.equals alone would accept it.
                Some(format!(
                    "java.util.Arrays.equals(java.util.Objects.requireNonNull({left}), java.util.Objects.requireNonNull({right}))"
                ))
            }
            _ => None,
        }
    }

    fn primitive_linq_array(&self, value: &Expr) -> Option<Type> {
        // Values which can emit statements or have user conversions must stay
        // on the general path. This also keeps evaluation order unchanged.
        if !matches!(value.kind, ExprKind::Ident(_))
            || !self.types.is_local(value)
            || self.types.operator(value).is_some()
            || self.types.recast(value).is_some()
        {
            return None;
        }
        if let Some(conversion) = self.types.conversion(value)
            && (conversion.owner != Type::own(yog_script_ids::system::ARRAY)
                || conversion.method != yog_script_ids::system::ARRAY_VIEW)
        {
            return None;
        }
        let Type::Array(item, 1) = self.types.of(value)? else {
            return None;
        };
        match item.as_ref() {
            Type::I8
            | Type::I16
            | Type::I32
            | Type::I64
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Bool
            | Type::Char
            | Type::F32
            | Type::F64 => Some((**item).clone()),
            _ => None,
        }
    }
}
