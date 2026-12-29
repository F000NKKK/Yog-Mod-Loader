//! Native lowering of the bundled numeric value contract, without widening the
//! callback/field ABI. Values use the very same Vec3 as native graphics mods.
use super::{Result, Scope, expression as emit, ident};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, BinOp, Expr, ExprKind, UnOp},
};
use yog_script_ids::system::VECTOR3;

pub(super) fn is_value(ty: &Type, types: &Types) -> bool {
    types.library_native_static(VECTOR3)
        && matches!(ty, Type::Own(name, args) if name == VECTOR3 && args.is_empty())
}

fn value(e: &Expr, types: &Types) -> bool {
    types.of(e).is_some_and(|ty| is_value(ty, types))
}

fn args_are(args: &[Arg], types: &Types, expected: impl Fn(&Expr) -> bool) -> bool {
    args.iter().all(|arg| {
        arg.name.is_none()
            && arg.pass.is_none()
            && types.conversion(&arg.value).is_none()
            && expected(&arg.value)
    })
}

pub(super) fn expression(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    if !types.library_native_static(VECTOR3) {
        return None;
    }
    let lower = |expr: &Expr| emit(expr, types, scope);
    let vec = |expr: &Expr| value(expr, types);
    let f32_value = |expr: &Expr| types.of(expr) == Some(&Type::F32);
    let expected_vector = vec(e);
    let scalar = f32_value(e);
    if types.conversion(e).is_some() {
        return None;
    }
    match &e.kind {
        ExprKind::Ident(name) if expected_vector => Some(
            if types
                .local_binding(e)
                .is_some_and(|id| scope.vector_locals.contains(&id))
            {
                ident("v", name)
            } else {
                Err("native Vector3 requires a local value".into())
            },
        ),
        ExprKind::New {
            args: Some(args),
            init,
            items,
            ..
        } if expected_vector => Some((|| {
            if args.len() != 3
                || !init.is_empty()
                || !items.is_empty()
                || !args_are(args, types, f32_value)
            {
                return Err("native Vector3 requires three exact f32 arguments".into());
            }
            scope.require_sdk_dependency()?;
            let args = args
                .iter()
                .map(|arg| lower(&arg.value))
                .collect::<Result<Vec<_>>>()?;
            Ok(format!(
                "::yog_api::graphics::Vec3::new({})",
                args.join(", ")
            ))
        })()),
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if vec(expr) && scalar => {
            let field = match name.text.as_str() {
                "X" => "x",
                "Y" => "y",
                "Z" => "z",
                _ => return None,
            };
            Some(lower(expr).map(|receiver| format!("({receiver}).{field}")))
        }
        ExprKind::Call { callee, args } => {
            let ExprKind::Member {
                expr,
                name,
                safe: false,
            } = &callee.kind
            else {
                return None;
            };
            let method = types.method(e)?;
            if method.owner.as_deref() != Some(VECTOR3) || method.extension {
                return None;
            }
            if types.native_static_receiver(expr, VECTOR3) {
                let operation = match (name.text.as_str(), scalar, expected_vector) {
                    ("Dot", true, false) => "dot",
                    ("Cross", false, true) => "cross",
                    _ => return None,
                };
                if args.len() != 2 || !args_are(args, types, vec) {
                    return None;
                }
                Some((|| {
                    Ok(format!(
                        "({}).{operation}({})",
                        lower(&args[0].value)?,
                        lower(&args[1].value)?
                    ))
                })())
            } else if vec(expr) && scalar && args.is_empty() {
                let operation = match name.text.as_str() {
                    "Length" => "length",
                    "LengthSquared" => "length_squared",
                    _ => return None,
                };
                Some(lower(expr).map(|receiver| format!("({receiver}).{operation}()")))
            } else {
                None
            }
        }
        ExprKind::Binary { op, left, right } if expected_vector && vec(left) => {
            if !types
                .operator(e)
                .is_some_and(|op| is_value(&op.owner, types))
            {
                return None;
            }
            let operator = match op {
                BinOp::Add if vec(right) => "+",
                BinOp::Sub if vec(right) => "-",
                BinOp::Mul if f32_value(right) => "*",
                BinOp::Div if f32_value(right) => "/",
                _ => return None,
            };
            Some((|| {
                Ok(format!("({} {operator} {})", lower(left)?, lower(right)?))
            })())
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } if expected_vector && vec(expr) => {
            if !types
                .operator(e)
                .is_some_and(|op| is_value(&op.owner, types))
            {
                return None;
            }
            Some(lower(expr).map(|receiver| format!("(-{receiver})")))
        }
        _ => None,
    }
}
