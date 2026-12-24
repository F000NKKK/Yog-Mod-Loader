//! Backend-independent, checked plans for collection terminals. No renderer
//! may recognize a method merely because an authored type shares its name.
use crate::{
    Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};

/// The exact primitive storage and checked operation used by native and JVM lowering.
pub struct ArrayLinq<'a> {
    pub source: &'a Expr,
    pub element: Type,
    pub operation: ArrayLinqOperation<'a>,
}

/// Operations that need no user callbacks and can avoid enumerator allocation.
pub enum ArrayLinqOperation<'a> {
    Count,
    LongCount,
    Any,
    SequenceEqual(&'a Expr),
}

impl Types {
    /// A proven terminal on local flat primitive storage. Do not remove
    /// user conversions, callbacks, nullable receivers or evaluation effects.
    pub fn array_linq<'a>(
        &self,
        call: &Expr,
        callee: &'a Expr,
        args: &'a [Arg],
    ) -> Option<ArrayLinq<'a>> {
        let ExprKind::Member {
            expr: source,
            name,
            safe: false,
        } = &callee.kind
        else {
            return None;
        };
        let used = self.method(call)?;
        if !used.extension
            || !used.library_linq_extension
            || used.owner.as_deref() != Some("Enumerable")
            || used.owner_arity != 0
            || used.rest_from.is_some()
        {
            return None;
        }
        let element = self.primitive_linq_array(source)?;
        if used.type_args.as_slice() != std::slice::from_ref(&element) {
            return None;
        }
        let operation = match (name.text.as_str(), args, &used.ret) {
            ("Count", [], Type::I32) => ArrayLinqOperation::Count,
            ("LongCount", [], Type::I64) => ArrayLinqOperation::LongCount,
            ("Any", [], Type::Bool) => ArrayLinqOperation::Any,
            ("SequenceEqual", [other], Type::Bool)
                if other.name.is_none()
                    && matches!(other.pass, None | Some(Pass::In))
                    && self.primitive_linq_array(&other.value) == Some(element.clone()) =>
            {
                ArrayLinqOperation::SequenceEqual(&other.value)
            }
            _ => return None,
        };
        Some(ArrayLinq {
            source,
            element,
            operation,
        })
    }

    fn primitive_linq_array(&self, value: &Expr) -> Option<Type> {
        if !matches!(value.kind, ExprKind::Ident(_))
            || !self.is_local(value)
            || self.operator(value).is_some()
            || self.recast(value).is_some()
        {
            return None;
        }
        if let Some(conversion) = self.conversion(value)
            && (conversion.owner != Type::own(yog_script_ids::system::ARRAY)
                || conversion.method != yog_script_ids::system::ARRAY_VIEW)
        {
            return None;
        }
        let Type::Array(item, 1) = self.of(value)? else {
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
