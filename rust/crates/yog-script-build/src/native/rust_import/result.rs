//! Non-escaping scalar Result replies from checked native Rust imports.
use yog_script_analyze::{
    Type as CheckedType, Types,
    ast::{Arg, Expr, ExprKind, Type, TypeKind},
};
use yog_script_ids::{members, system};

use super::{Result, emit, scalar};

#[derive(Clone, PartialEq, Eq)]
enum Payload {
    Scalar(&'static str),
    Record(String),
    Compound(String),
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::native) struct Reply {
    payload: Payload,
    nullable: bool,
}

impl Reply {
    fn new(scalar: &'static str, nullable: bool) -> Option<Self> {
        (!nullable || scalar != "()").then_some(Self {
            payload: Payload::Scalar(scalar),
            nullable,
        })
    }

    fn record(name: &str, nullable: bool) -> Self {
        Self {
            payload: Payload::Record(name.into()),
            nullable,
        }
    }

    fn compound(name: &str, nullable: bool) -> Self {
        Self {
            payload: Payload::Compound(name.into()),
            nullable,
        }
    }

    fn is_compound(&self) -> bool {
        !matches!(self.payload, Payload::Scalar(_))
    }

    pub(super) fn payload_type(&self) -> Result<String> {
        let Payload::Scalar(scalar) = self.payload else {
            return Err("verified compound replies use their generated adapter".into());
        };
        Ok(if self.nullable {
            format!("::std::option::Option<{scalar}>")
        } else {
            scalar.into()
        })
    }

    pub(super) fn rust_type(&self) -> Result<String> {
        Ok(format!(
            "::std::result::Result<{}, String>",
            self.payload_type()?
        ))
    }
}

/// Restrict this stage to Copy scalar (or unit/nullable scalar) successes
/// and owned text errors. The checked intrinsic, not a same-named source enum, owns Result.
fn written_payload<'a>(ty: &'a Type, types: &Types) -> Option<(&'a Type, bool)> {
    if !types.library_result() {
        return None;
    }
    let TypeKind::Path { path, args } = &ty.kind else {
        return None;
    };
    if !matches!(path.as_slice(), [name] if name.text == system::RESULT)
        && !matches!(path.as_slice(), [root, name] if root.text == system::ROOT && name.text == system::RESULT)
    {
        return None;
    }
    let [ok, error] = args.as_slice() else {
        return None;
    };
    if !emit::text::written_string(error) {
        return None;
    }
    Some(match &ok.kind {
        TypeKind::Nullable(item) => (item.as_ref(), true),
        _ => (ok, false),
    })
}

pub(in crate::native) fn written(ty: &Type, types: &Types) -> Option<Reply> {
    let (ok, nullable) = written_payload(ty, types)?;
    let scalar = if matches!(&ok.kind, TypeKind::Path {path,args} if args.is_empty()
        && path.len()==1 && (yog_script_analyze::builtin_type(&path[0].text)
            .or_else(|| yog_script_analyze::system_type(&path[0].text)) == Some(CheckedType::Void)))
    {
        "()"
    } else {
        scalar(ok, false).ok()?
    };
    Reply::new(scalar, nullable)
}

pub(super) fn written_optional(ty: &Type, types: &Types) -> Option<Reply> {
    let TypeKind::Nullable(item) = &ty.kind else {
        return None;
    };
    written(item, types)
}

fn written_scoped(ty: &Type, types: &Types, scope: &emit::Scope<'_>) -> Option<Reply> {
    if let Some(reply) = written(ty, types) {
        return Some(reply);
    }
    let (ok, nullable) = written_payload(ty, types)?;
    if let Some(name) = crate::native::verified_import::written_root_compound(ok, scope) {
        return Some(Reply::compound(name, nullable));
    }
    let name = super::record_name(ok)?;
    crate::native::verified_import::record(name, scope)?;
    Some(Reply::record(name, nullable))
}

fn written_optional_scoped(ty: &Type, types: &Types, scope: &emit::Scope<'_>) -> Option<Reply> {
    let TypeKind::Nullable(item) = &ty.kind else {
        return None;
    };
    written_scoped(item, types, scope)
}

pub(in crate::native) fn is_optional(value: &CheckedType, types: &Types) -> bool {
    matches!(value, CheckedType::Nullable(item) if is_result(item, types))
}

pub(in crate::native) fn is_result(value: &CheckedType, types: &Types) -> bool {
    types.library_result()
        && matches!(value, CheckedType::Own(name, args) if name==system::RESULT && args.len()==2)
}

fn checked(value: &CheckedType, types: &Types, scope: &emit::Scope<'_>) -> Option<Reply> {
    if !is_result(value, types) {
        return None;
    }
    let CheckedType::Own(_, args) = value else {
        return None;
    };
    let [ok, CheckedType::String] = args.as_slice() else {
        return None;
    };
    let (ok, nullable) = match ok {
        CheckedType::Nullable(item) => (item.as_ref(), true),
        _ => (ok, false),
    };
    if let Some(name) = crate::native::verified_import::root_compound(ok, scope) {
        return Some(Reply::compound(name, nullable));
    }
    if let CheckedType::Own(name, args) = ok
        && args.is_empty()
        && crate::native::verified_import::record(name, scope).is_some()
    {
        return Some(Reply::record(name, nullable));
    }
    let scalar = if ok == &CheckedType::Void {
        "()"
    } else {
        emit::local_scalar(ok).ok()?
    };
    Reply::new(scalar, nullable)
}

pub(in crate::native) fn direct(value: &Expr, types: &Types, scope: &emit::Scope<'_>) -> bool {
    matches!(&value.kind, ExprKind::Call { .. })
        && types
            .method(value)
            .is_some_and(|m| super::is_call(m, scope))
        && types
            .of(value)
            .and_then(|t| checked(t, types, scope))
            .is_some_and(|reply| {
                !reply.is_compound()
                    || types.method(value).is_some_and(|m| {
                        crate::native::verified_import::selected(m, scope).is_some()
                    })
            })
}

pub(in crate::native) fn direct_optional(
    value: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> bool {
    matches!(&value.kind, ExprKind::Call { .. })
        && types
            .method(value)
            .is_some_and(|m| super::is_call(m, scope))
        && matches!(types.of(value), Some(CheckedType::Nullable(item)) if checked(item, types, scope).is_some_and(|reply| !reply.is_compound() || types.method(value).is_some_and(|m| crate::native::verified_import::selected(m,scope).is_some())))
}

pub(in crate::native) fn optional_local(
    item: &CheckedType,
    declared: Option<&Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    if !is_result(item, types) {
        return None;
    }
    Some((|| {
        let reply = checked(item, types, scope).ok_or("unsupported native Rust Result payload")?;
        if mutable
            || !direct_optional(value, types, scope)
            || declared.is_some_and(|ty| {
                written_optional_scoped(ty, types, scope).as_ref() != Some(&reply)
            })
        {
            return Err(
                "native optional Rust Result requires an immutable local from a direct TryImport"
                    .into(),
            );
        }
        emit::call_result_import(value, types, scope)
    })())
}

pub(in crate::native) fn local(
    declared: Option<&Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    let kind = types.of(value)?;
    if !is_result(kind, types) {
        return None;
    }
    Some((|| {
        let reply = checked(kind, types, scope).ok_or("unsupported native Rust Result payload")?;
        if mutable
            || !direct(value, types, scope)
            || declared.is_some_and(|ty| written_scoped(ty, types, scope).as_ref() != Some(&reply))
        {
            return Err(
                "native Rust Result requires an immutable local from a direct import".into(),
            );
        }
        emit::call_result_import(value, types, scope)
    })())
}

pub(in crate::native) fn method(
    e: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    lower_method(e, types, scope, Access::Borrow)
}

/// A terminal return may move the checked immutable Result's owned error.
pub(in crate::native) fn returned_error(
    e: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
) -> Option<Result<String>> {
    if !matches!(types.of(e), Some(CheckedType::Nullable(item)) if item.as_ref() == &CheckedType::String)
        || !types
            .method(e)
            .is_some_and(|method| method.name == members::ERROR_OR_NULL)
    {
        return None;
    }
    lower_method(e, types, scope, Access::Return)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Borrow,
    Return,
}

fn lower_method(
    e: &Expr,
    types: &Types,
    scope: &emit::Scope<'_>,
    access: Access,
) -> Option<Result<String>> {
    let ExprKind::Call { callee, args } = &e.kind else {
        return None;
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    let receiver = types.of(expr)?;
    if !is_result(receiver, types) {
        return None;
    }
    Some((|| {
        let reply =
            checked(receiver, types, scope).ok_or("unsupported native Rust Result payload")?;
        let method = types.method(e).ok_or("unchecked native Result method")?;
        if scope.host_services.is_none()
            || method.owner.as_deref() != Some(system::RESULT)
            || method.owner_arity != 2
            || method.extension
            || method.overload != 0
            || method.generics != 0
            || method.name != name.text
            || method.taken.len() != args.len()
            || method
                .taken
                .iter()
                .zip(args)
                .any(|(t, a)| types.of(&a.value) != Some(t) || a.name.is_some() || a.pass.is_some())
        {
            return Err("unsupported native Rust Result method".into());
        }
        let receiver = Receiver::new(expr, reply, types, scope, access)?;
        receiver.render(method.name.as_str(), args, types, scope)
    })())
}

struct Receiver {
    value: String,
    reply: Reply,
    owned: bool,
}

impl Receiver {
    fn new(
        expr: &Expr,
        reply: Reply,
        types: &Types,
        scope: &emit::Scope<'_>,
        access: Access,
    ) -> Result<Self> {
        let direct = direct(expr, types, scope);
        let owned = direct || access == Access::Return;
        let value = if direct {
            emit::call_result_import(expr, types, scope)?
        } else if types
            .local_binding(expr)
            .is_some_and(|id| scope.import_result_locals.contains(&id))
            && let ExprKind::Ident(name) = &expr.kind
        {
            emit::ident("v", name)?
        } else if let ExprKind::Ident(name) = &expr.kind
            && let Some((binding, item)) = scope.nullable_values.get(name)
            && types.local_binding(expr) == Some(*binding)
            && types.of(expr) == Some(item)
            && checked(item, types, scope).as_ref() == Some(&reply)
        {
            let borrow = if owned { "" } else { ".as_ref()" };
            format!(
                "({}){borrow}.expect(\"checked non-null Rust Result\")",
                emit::ident("v", name)?
            )
        } else {
            return Err(
                "native Result receiver must be a direct import or its immutable local".into(),
            );
        };
        Ok(Self {
            value,
            reply,
            owned,
        })
    }

    fn render(
        &self,
        name: &str,
        args: &[Arg],
        types: &Types,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        let receiver = &self.value;
        match (name, args) {
            (members::IS_OK, []) => Ok(format!("({receiver}).is_ok()")),
            (members::IS_ERR, []) => Ok(format!("({receiver}).is_err()")),
            (members::ERROR_OR_NULL, []) if self.owned => Ok(format!("({receiver}).err()")),
            (members::ERROR_OR_NULL, []) => Ok(format!("({receiver}).as_ref().err().cloned()")),
            (members::UNWRAP_OR, [fallback]) if matches!(self.reply.payload, Payload::Scalar(scalar) if scalar != "()") =>
            {
                let fallback = if self.reply.nullable {
                    emit::nullable_import_value(&fallback.value, types, scope)?
                } else {
                    emit::expression(&fallback.value, types, scope)?
                };
                Ok(format!(
                    "({receiver}).as_ref().copied().unwrap_or({fallback})"
                ))
            }
            (members::UNWRAP, [])
                if matches!(&self.reply.payload, Payload::Compound(name)
                if crate::native::verified_import::enumeration(name, scope).is_some_and(|e| e.tag.is_none())) =>
            {
                Ok(format!(
                    "match &({receiver}) {{ Ok(value) => *value, Err(error) => panic!(\"`Unwrap()` on an error: Err({{}})\", error) }}"
                ))
            }
            (members::UNWRAP, [])
                if self.owned
                    && !self.reply.nullable
                    && matches!(&self.reply.payload, Payload::Compound(name)
                        if crate::native::verified_import::enumeration(name, scope)
                            .is_some_and(|e| e.tag.is_some())) =>
            {
                Ok(format!(
                    "match ({receiver}) {{ Ok(value) => value, Err(error) => panic!(\"`Unwrap()` on an error: Err({{}})\", error) }}"
                ))
            }
            (members::UNWRAP, []) if matches!(self.reply.payload, Payload::Compound(_)) => {
                if self.owned {
                    return Err(
                        "verified native compound unwrap requires a borrowed immutable Result"
                            .into(),
                    );
                }
                let value = if self.reply.nullable {
                    "value.as_ref()"
                } else {
                    "value"
                };
                Ok(format!(
                    "match ({receiver}).as_ref() {{ Ok(value) => {value}, Err(error) => panic!(\"`Unwrap()` on an error: Err({{}})\", error) }}"
                ))
            }
            (members::UNWRAP, []) if self.reply.is_compound() => {
                if self.owned || !self.reply.nullable {
                    return Err("verified native record unwrap requires a borrowed immutable Result with nullable payload".into());
                }
                Ok(format!(
                    "match ({receiver}).as_ref() {{ Ok(value) => value.as_ref(), Err(error) => panic!(\"`Unwrap()` on an error: Err({{}})\", error) }}"
                ))
            }
            (members::UNWRAP, []) => Ok(format!(
                "match &({receiver}) {{ Ok(value) => *value, Err(error) => panic!(\"`Unwrap()` on an error: Err({{}})\", error) }}"
            )),
            (members::EXPECT, [message])
                if !self.reply.is_compound()
                    && types.of(&message.value) == Some(&CheckedType::String) =>
            {
                let message = emit::expression(&message.value, types, scope)?;
                Ok(format!(
                    "{{ let ys_result = &({receiver}); let ys_message = {message}; match ys_result {{ Ok(value) => *value, Err(error) => panic!(\"{{}}: Err({{}})\", ys_message, error) }} }}"
                ))
            }
            _ => Err("unsupported native Rust Result operation".into()),
        }
    }
}
