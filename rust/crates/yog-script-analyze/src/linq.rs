//! Backend-independent, checked plans for collection terminals. No renderer
//! may recognize a method merely because an authored type shares its name.
use crate::{
    CollectionKind, Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};

/// The exact primitive storage and checked operation used by native and JVM lowering.
pub struct PrimitiveLinq<'a> {
    pub source: &'a Expr,
    pub element: Type,
    pub storage: SequenceStorage,
    pub operation: PrimitiveLinqOperation<'a>,
}

/// The checked storage contract; backends decide which forms are contiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceStorage {
    Array,
    Collection(CollectionKind),
}

/// Operations that need no user callbacks and can avoid enumerator allocation.
pub enum PrimitiveLinqOperation<'a> {
    Count,
    LongCount,
    Any,
    ToArray,
    SequenceEqual(&'a Expr, SequenceStorage),
}

impl Types {
    /// A proven terminal on local flat primitive storage. Do not remove
    /// user conversions, callbacks, nullable receivers or evaluation effects.
    pub fn primitive_linq<'a>(
        &self,
        call: &Expr,
        callee: &'a Expr,
        args: &'a [Arg],
    ) -> Option<PrimitiveLinq<'a>> {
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
        let (element, storage) = self.primitive_storage(source)?;
        if used.type_args.as_slice() != std::slice::from_ref(&element) {
            return None;
        }
        let operation = match (name.text.as_str(), args, &used.ret) {
            ("Count", [], Type::I32) => PrimitiveLinqOperation::Count,
            ("LongCount", [], Type::I64) => PrimitiveLinqOperation::LongCount,
            ("Any", [], Type::Bool) => PrimitiveLinqOperation::Any,
            ("ToArray", [], Type::Array(_, 1))
                if self.of(call) == Some(&Type::Array(Box::new(element.clone()), 1)) =>
            {
                PrimitiveLinqOperation::ToArray
            }
            ("SequenceEqual", [other], Type::Bool)
                if other.name.is_none() && matches!(other.pass, None | Some(Pass::In)) =>
            {
                let (other_element, other_storage) = self.primitive_storage(&other.value)?;
                if element != other_element {
                    return None;
                }
                PrimitiveLinqOperation::SequenceEqual(&other.value, other_storage)
            }
            _ => return None,
        };
        Some(PrimitiveLinq {
            source,
            element,
            storage,
            operation,
        })
    }

    fn primitive_storage(&self, value: &Expr) -> Option<(Type, SequenceStorage)> {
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
        let ty = self.of(value)?;
        let (item, storage) = match ty {
            Type::Array(item, 1) => (item.as_ref(), SequenceStorage::Array),
            _ => {
                let (kind, item) = self.collections().checked(ty)?;
                (item, SequenceStorage::Collection(kind))
            }
        };
        match item {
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
            | Type::F64 => Some((item.clone(), storage)),
            _ => None,
        }
    }
}
