//! Native lowering of bundled numerical values, sharing the SDK graphics
//! carriers and one checked operation resolver for both dimensions.
use super::{Result, Scope, expression as emit, ident};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, BinOp, Expr, ExprKind, UnOp},
};
use yog_script_ids::system::{VECTOR2, VECTOR3};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Vector {
    owner: &'static str,
    carrier: &'static str,
    coordinates: usize,
}

const VECTORS: [Vector; 2] = [
    Vector {
        owner: VECTOR2,
        carrier: "::yog_api::graphics::Vec2",
        coordinates: 2,
    },
    Vector {
        owner: VECTOR3,
        carrier: "::yog_api::graphics::Vec3",
        coordinates: 3,
    },
];

impl Vector {
    fn resolve(ty: &Type, types: &Types) -> Option<Self> {
        let Type::Own(name, args) = ty else {
            return None;
        };
        if !args.is_empty() {
            return None;
        }
        Self::owner(name, types)
    }

    fn owner(name: &str, types: &Types) -> Option<Self> {
        VECTORS
            .into_iter()
            .find(|vector| name == vector.owner && types.library_native_static(vector.owner))
    }

    fn value(self, e: &Expr, types: &Types) -> bool {
        types.of(e).and_then(|ty| Self::resolve(ty, types)) == Some(self)
    }
}

pub(in crate::native) fn layout(ty: &Type, types: &Types) -> Option<&'static str> {
    Vector::resolve(ty, types).map(|v| v.carrier)
}

pub(in crate::native) fn declared(
    ty: &yog_script_analyze::ast::Type,
    types: &Types,
) -> Option<&'static str> {
    Vector::owner(types.written_native(ty)?, types).map(|v| v.carrier)
}

fn args_are(args: &[Arg], types: &Types, expected: impl Fn(&Expr) -> bool) -> bool {
    args.iter().all(|arg| {
        arg.name.is_none()
            && arg.pass.is_none()
            && types.conversion(&arg.value).is_none()
            && types.recast(&arg.value).is_none()
            && expected(&arg.value)
    })
}

pub(super) fn expression(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let lower = |expr: &Expr| emit(expr, types, scope);
    let resolve = |expr: &Expr| types.of(expr).and_then(|ty| Vector::resolve(ty, types));
    let f32_value = |expr: &Expr| types.of(expr) == Some(&Type::F32);
    let expected_vector = resolve(e);
    let scalar = f32_value(e);
    if types.conversion(e).is_some() || types.recast(e).is_some() {
        return None;
    }
    match &e.kind {
        ExprKind::Ident(name)
            if expected_vector.is_some() && scope.instance_field(e, types).is_none() =>
        {
            if let Some(result) = super::nullable::read(e, types, scope) {
                return Some(result);
            }
            Some(
                if types
                    .local_binding(e)
                    .is_some_and(|id| scope.vector_locals.contains(&id))
                {
                    ident("v", name)
                } else {
                    Err("native numerical vector requires a local value".into())
                },
            )
        }
        ExprKind::New {
            args: Some(args),
            init,
            items,
            ..
        } if expected_vector.is_some() => Some((|| {
            let vector = expected_vector.ok_or("unchecked numerical vector")?;
            if args.len() != vector.coordinates
                || !init.is_empty()
                || !items.is_empty()
                || !args_are(args, types, f32_value)
            {
                return Err(format!(
                    "native {} requires {} exact f32 arguments",
                    vector.owner, vector.coordinates
                ));
            }
            scope.require_sdk_dependency()?;
            let args = args
                .iter()
                .map(|arg| lower(&arg.value))
                .collect::<Result<Vec<_>>>()?;
            Ok(format!("{}::new({})", vector.carrier, args.join(", ")))
        })()),
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if scalar => {
            let vector = resolve(expr)?;
            let field = match name.text.as_str() {
                "X" => "x",
                "Y" => "y",
                "Z" if vector.coordinates == 3 => "z",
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
            let vector = Vector::owner(method.owner.as_deref()?, types)?;
            if method.extension {
                return None;
            }
            if types.native_static_receiver(expr, vector.owner) {
                let operation = match (name.text.as_str(), scalar, expected_vector) {
                    ("Dot", true, None) => "dot",
                    ("Cross", false, Some(result))
                        if result == vector && vector.coordinates == 3 =>
                    {
                        "cross"
                    }
                    _ => return None,
                };
                if args.len() != 2 || !args_are(args, types, |arg| vector.value(arg, types)) {
                    return None;
                }
                Some((|| {
                    Ok(format!(
                        "({}).{operation}({})",
                        lower(&args[0].value)?,
                        lower(&args[1].value)?
                    ))
                })())
            } else if vector.value(expr, types) && scalar && args.is_empty() {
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
        ExprKind::Binary { op, left, right } if expected_vector.is_some() => {
            let vector = expected_vector?;
            if !vector.value(left, types)
                || !types
                    .operator(e)
                    .is_some_and(|op| Vector::resolve(&op.owner, types) == Some(vector))
            {
                return None;
            }
            let operator = match op {
                BinOp::Add if vector.value(right, types) => "+",
                BinOp::Sub if vector.value(right, types) => "-",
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
        } if expected_vector.is_some() => {
            let vector = expected_vector?;
            if !vector.value(expr, types)
                || !types
                    .operator(e)
                    .is_some_and(|op| Vector::resolve(&op.owner, types) == Some(vector))
            {
                return None;
            }
            Some(lower(expr).map(|receiver| format!("(-{receiver})")))
        }
        _ => None,
    }
}
