//! Share straight-line native value methods with the downstream optimizer.
//! This is an ordinary Rust inline hint, not an always-inline requirement.

use super::emit::{Scope, local_scalar};
use yog_script_analyze::{
    Type, Types,
    ast::{Binding, Decl, Expr, ExprKind, Method, MethodBody, Modifier, Stmt, TypeKind},
};

pub(super) fn hint(
    declaration: &Decl,
    method: &Method,
    types: &Types,
    scope: &Scope<'_>,
) -> &'static str {
    if !declaration.has(Modifier::Public)
        || !declaration.has(Modifier::Readonly)
        || declaration.has(Modifier::Static)
        || !method
            .ret
            .as_ref()
            .is_some_and(|ty| written_value(ty, scope))
        || method
            .params
            .iter()
            .any(|param| param.pass.is_some() || !written_value(&param.ty, scope))
    {
        return "";
    }
    let eligible = match method.body.as_ref() {
        Some(MethodBody::Expr(expr)) => value_expression(expr, types, scope),
        Some(MethodBody::Block(block)) => block.stmts.iter().all(|stmt| match stmt {
            Stmt::Local {
                binding: Binding::One(_),
                value: Some(value),
                mutable: false,
                ..
            }
            | Stmt::Return(Some(value), _) => value_expression(value, types, scope),
            _ => false,
        }),
        None => false,
    };
    if eligible { "#[inline]\n" } else { "" }
}

pub(super) fn getter_hint(
    declaration: &Decl,
    expr: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> &'static str {
    if declaration.has(Modifier::Public) && value_expression(expr, types, scope) {
        "#[inline]\n"
    } else {
        ""
    }
}

fn written_value(ty: &yog_script_analyze::ast::Type, scope: &Scope<'_>) -> bool {
    let TypeKind::Path { path, args } = &ty.kind else {
        return false;
    };
    let [name] = path.as_slice() else {
        return false;
    };
    args.is_empty()
        && (matches!(
            name.text.as_str(),
            "i32" | "i64" | "u8" | "f32" | "f64" | "bool"
        ) || scope.record_types.contains(name.text.as_str()))
}

fn value_type(ty: &Type, scope: &Scope<'_>) -> bool {
    local_scalar(ty).is_ok() || scope.record_name(ty).is_some()
}

/// Limit the hint to checked value expressions, not direct loop bodies,
/// allocations, collection processing, borrows, or ownership transfers.
/// This is a shape heuristic, not transitive purity/effect analysis. The
/// downstream compiler still decides on the actual cost of inlining.
fn value_expression(expr: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    if !types.of(expr).is_some_and(|ty| value_type(ty, scope))
        || types.operator(expr).is_some()
        || types.conversion(expr).is_some()
    {
        return false;
    }
    let value = |e| value_expression(e, types, scope);
    match &expr.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Unit { .. }
        | ExprKind::Bool(_)
        | ExprKind::Ident(_) => true,
        ExprKind::Member {
            expr, safe: false, ..
        } => matches!(expr.kind, ExprKind::This) || value(expr),
        ExprKind::Unary { expr, .. } | ExprKind::Cast { expr, .. } => value(expr),
        ExprKind::Binary { left, right, .. } => value(left) && value(right),
        ExprKind::Conditional {
            cond,
            then,
            otherwise,
        } => value(cond) && value(then) && value(otherwise),
        // A checked positional record constructor is a scalar/value
        // aggregate, not a heap allocation. Its components are still checked.
        ExprKind::New {
            args: Some(args),
            init,
            items,
            ..
        } if types
            .of(expr)
            .is_some_and(|ty| scope.record_name(ty).is_some())
            && init.is_empty()
            && items.is_empty() =>
        {
            args.iter()
                .all(|arg| arg.pass.is_none() && arg.name.is_none() && value(&arg.value))
        }
        ExprKind::Call { callee, args } => {
            let Some(method) = types.method(expr) else {
                return false;
            };
            method.taken.iter().all(|ty| value_type(ty, scope))
                && args
                    .iter()
                    .all(|arg| arg.pass.is_none() && arg.name.is_none() && value(&arg.value))
                && match &callee.kind {
                    ExprKind::Ident(name) => scope.instance_methods.contains(name.as_str()),
                    ExprKind::Member {
                        expr, safe: false, ..
                    } => {
                        matches!(expr.kind, ExprKind::This)
                            || value(expr)
                            || (types.library_math()
                                && matches!(&expr.kind, ExprKind::Ident(owner) if owner == yog_script_ids::system::MATH)
                                && !types.is_local(expr))
                            || types.native_static_receiver(expr, yog_script_ids::system::RGB332)
                    }
                    _ => false,
                }
        }
        _ => false,
    }
}
