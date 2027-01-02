//! Native immutable text reads borrow UTF-8 without allocating;
//! positions and comparisons preserve the JVM's UTF-16 code-unit contract.
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, BinOp, Expr, ExprKind, Param, StrSeg, Type as Written, TypeKind},
};
use yog_script_ids::{clr, members};

use super::{Result, Scope, expression, ident};

/// Only the unambiguous built-in `string` syntax; this does not add text to
/// the provider or async return ABI.
pub(in crate::native) fn written_string(ty: &Written) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args } if args.is_empty() && path.len() == 1 && path[0].text == yog_script_analyze::words::string::WORD.text)
}

/// Admit an ordinary text parameter using the same lexical loan in every
/// native method owner. Ownership transfer and wire parameters are separate.
pub(in crate::native) fn bind_borrowed_parameter(
    param: &Param,
    scope: &mut Scope<'_>,
) -> Result<String> {
    if !written_string(&param.ty)
        || param.pass.is_some()
        || param.extension
        || param.params
        || param.lifetime.is_some()
        || param.default.is_some()
    {
        return Err("native text requires an ordinary nonescaping parameter".into());
    }
    scope.borrowed_text.insert(Types::binding_id(&param.name));
    Ok("&str".into())
}

/// An owned nullable text result is distinct from an escaped borrowed
/// text return or a provider wire type.
pub(in crate::native) fn written_optional_string(ty: &Written) -> bool {
    matches!(&ty.kind, TypeKind::Nullable(item) if written_string(item))
}

/// Text comes from a proved local/parameter or a plain literal. SDK field
/// projections are handled by the event emitter before this pass.
pub(super) fn read(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    if types.of(e)? != &Type::String {
        return None;
    }
    if let Some(field) = scope.instance_field(e, types) {
        return Some(ident("f", field).map(|name| format!("self.{name}.as_str()")));
    }
    match &e.kind {
        ExprKind::Ident(name) if types.is_local(e) => Some(
            if types
                .local_binding(e)
                .is_some_and(|binding| scope.borrowed_text.contains(&binding))
            {
                ident("v", name)
            } else if types
                .local_binding(e)
                .is_some_and(|id| scope.owned_text.contains(&id))
            {
                ident("v", name).map(|name| format!("{name}.as_str()"))
            } else {
                Err("native text must have a checked borrowed or owned source".into())
            },
        ),
        ExprKind::Str(parts) => Some((|| {
            let mut value = String::new();
            for part in parts {
                match part {
                    StrSeg::Text(text) => value.push_str(text),
                    _ => {
                        return Err(
                            "native text interpolation requires owned string support".into()
                        );
                    }
                }
            }
            Ok(format!("{value:?}"))
        })()),
        _ => None,
    }
}

/// The intrinsic string + string evaluates both operands once and owns its
/// resulting buffer. Callers may lend it for the expression or keep ownership.
pub(super) fn concatenate(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let ExprKind::Binary {
        op: BinOp::Add,
        left,
        right,
    } = &e.kind
    else {
        return None;
    };
    if types.of(e)? != &Type::String
        || types.of(left)? != &Type::String
        || types.of(right)? != &Type::String
        || types.operator(e).is_some()
        || types.conversion(e).is_some()
        || types.recast(e).is_some()
    {
        return None;
    }
    Some((|| {
        let left = expression(left, types, scope)?;
        let right = expression(right, types, scope)?;
        Ok(format!(r#"format!("{{}}{{}}", {left}, {right})"#))
    })())
}

/// Only checked, explicitly owned local text can be transferred.
pub(in crate::native) fn move_argument(
    e: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let ExprKind::Ident(name) = &e.kind else {
        return Err("native text move requires an owned local".into());
    };
    if types.of(e) != Some(&Type::String)
        || !types.is_local(e)
        || !types
            .local_binding(e)
            .is_some_and(|id| scope.owned_text.contains(&id))
        || types.conversion(e).is_some()
        || types.recast(e).is_some()
    {
        return Err("native text move requires exact owned storage".into());
    }
    ident("v", name)
}

pub(super) fn property(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &e.kind
    else {
        return None;
    };
    if types.of(expr)? != &Type::String
        || name.text != members::LENGTH
        || types.of(e)? != &Type::I32
    {
        return None;
    }
    Some(expression(expr, types, scope).map(|value| length(&value)))
}

fn length(value: &str) -> String {
    format!("i32::try_from(({value}).encode_utf16().count()).expect(\"Yog string length\")")
}

pub(super) fn equality(
    op: BinOp,
    e: &Expr,
    left: &Expr,
    right: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    if types.of(left)? != &Type::String
        || types.of(right)? != &Type::String
        || types.of(e)? != &Type::Bool
    {
        return None;
    }
    let op = match op {
        BinOp::Eq => "==",
        BinOp::NotEq => "!=",
        _ => return None,
    };
    Some((|| {
        Ok(format!(
            "(({}) {op} ({}))",
            expression(left, types, scope)?,
            expression(right, types, scope)?
        ))
    })())
}

/// Only resolved members of the intrinsic String with exact argument and
/// result types; a user extension or another overload cannot take this path.
pub(super) fn call(
    e: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    if types.of(expr)? != &Type::String {
        return None;
    }
    let method = types.method(e)?;
    if method.owner.as_deref() != Some(clr::STRING)
        || method.extension
        || method.params.as_slice() != [Type::String]
    {
        return None;
    }
    let [arg] = args else { return None };
    if arg.name.is_some()
        || arg.pass.is_some()
        || types.of(&arg.value)? != &Type::String
        || types.conversion(&arg.value).is_some()
        || types.recast(&arg.value).is_some()
    {
        return None;
    }
    let name = name.text.as_str();
    let result = types.of(e)?;
    if !matches!(
        (name, result),
        (
            members::STARTS_WITH | members::ENDS_WITH | members::CONTAINS | members::EQUALS,
            Type::Bool
        ) | (
            members::INDEX_OF | members::LAST_INDEX_OF | members::COMPARE_TO,
            Type::I32
        )
    ) {
        return None;
    }
    Some((|| {
        let x = expression(expr, types, scope)?;
        let y = expression(&arg.value, types, scope)?;
        Ok(match name {
            members::STARTS_WITH => format!("({x}).starts_with({y})"),
            members::ENDS_WITH => format!("({x}).ends_with({y})"),
            members::CONTAINS => format!("({x}).contains({y})"),
            members::EQUALS => format!("(({x}) == ({y}))"),
            members::INDEX_OF => position(&x, &y, "find"),
            members::LAST_INDEX_OF => position(&x, &y, "rfind"),
            members::COMPARE_TO => compare(&x, &y),
            _ => unreachable!("checked string method"),
        })
    })())
}

/// UTF-8 search finds the same complete scalar sequence; convert its byte
/// boundary to the number of preceding UTF-16 units. Empty needles retain
/// Java's first/last positions. Both source operands are evaluated once.
fn position(value: &str, needle: &str, search: &str) -> String {
    let units = length("&__ys_text[..__ys_at]");
    format!(
        "({{ let __ys_text = {value}; let __ys_needle = {needle}; match __ys_text.{search}(__ys_needle) {{ Some(__ys_at) => {units}, None => -1i32 }} }})"
    )
}

/// Java CompareTo's exact first differing UTF-16 unit subtraction (not
/// UTF-8 ordering and not merely the sign). If one is a prefix, the
/// remaining iterator's unit count gives the difference without allocation.
fn compare(x: &str, y: &str) -> String {
    format!(
        "({{ let mut __ys_a = ({x}).encode_utf16(); let mut __ys_b = ({y}).encode_utf16(); loop {{ match (__ys_a.next(), __ys_b.next()) {{ (Some(a), Some(b)) if a == b => {{}}, (Some(a), Some(b)) => break i32::from(a) - i32::from(b), (Some(_), None) => break i32::try_from(1 + __ys_a.count()).expect(\"Yog string length\"), (None, Some(_)) => break -i32::try_from(1 + __ys_b.count()).expect(\"Yog string length\"), (None, None) => break 0i32 }} }} }})"
    )
}
