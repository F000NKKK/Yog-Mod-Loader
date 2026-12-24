mod body;
pub(super) use body::Body;

use std::collections::BTreeSet;

use yog_script_analyze::{
    Type, Types,
    ast::{self, BinOp, Expr, ExprKind, Pass, TypeKind, UnOp},
};

use super::{PublicConstants, Result, numeric_type};

pub(super) fn ident(prefix: &str, name: &str) -> Result<String> {
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return Err(format!("unsupported native identifier: {name}"));
    }
    Ok(format!("{prefix}_{name}"))
}

pub(super) fn decl_type(ty: &ast::Type) -> Result<String> {
    match &ty.kind {
        TypeKind::Path { path, args } if path.len() == 1 && args.is_empty() => {
            match path[0].text.as_str() {
                name @ ("i32" | "f64" | "bool") => Ok(name.into()),
                name => Err(format!("unsupported native type: {name}")),
            }
        }
        TypeKind::Array { item, rank: 1 } => Ok(format!("Vec<{}>", scalar_decl(item)?)),
        _ => Err("unsupported native type".into()),
    }
}

fn scalar_decl(ty: &ast::Type) -> Result<String> {
    let name = decl_type(ty)?;
    if name.starts_with("Vec<") {
        return Err("nested native arrays are not supported".into());
    }
    Ok(name)
}

fn ty<'a>(types: &'a Types, expr: &Expr) -> Result<&'a Type> {
    types
        .of(expr)
        .ok_or_else(|| "native expression has no checked type".into())
}

pub(super) fn checked_type(ty: &Type) -> Result<String> {
    match ty {
        Type::Array(item, 1) => Ok(format!("Vec<{}>", numeric_type(item)?)),
        _ => Ok(numeric_type(ty)?.into()),
    }
}

#[derive(Clone, Default)]
pub(super) struct Scope<'a> {
    pub owner: Option<&'a str>,
    pub constants: BTreeSet<&'a str>,
    pub fields: BTreeSet<&'a str>,
    pub static_methods: BTreeSet<&'a str>,
    pub instance_methods: BTreeSet<&'a str>,
    pub properties: BTreeSet<&'a str>,
    pub borrowed_parameters: BTreeSet<&'a str>,
    pub public_constants: Option<&'a PublicConstants<'a>>,
    pub record_parameters: Option<BTreeSet<&'a str>>,
    pub record_types: BTreeSet<&'a str>,
}

impl Scope<'_> {
    pub(super) fn decl_type(&self, ty: &ast::Type) -> Result<String> {
        match &ty.kind {
            TypeKind::Path { path, args }
                if path.len() == 1
                    && args.is_empty()
                    && self.record_types.contains(path[0].text.as_str()) =>
            {
                Ok(format!("Ys{}", path[0].text))
            }
            TypeKind::Array { item, rank: 1 } => {
                let item = self.decl_type(item)?;
                if item.starts_with("Vec<") {
                    return Err("nested native arrays are not supported".into());
                }
                Ok(format!("Vec<{item}>"))
            }
            _ => decl_type(ty),
        }
    }

    pub(super) fn checked_type(&self, ty: &Type) -> Result<String> {
        match ty {
            Type::Own(name, args)
                if args.is_empty() && self.record_types.contains(name.as_str()) =>
            {
                Ok(format!("Ys{name}"))
            }
            Type::Array(item, 1) if matches!(item.as_ref(), Type::Own(name,args) if args.is_empty() && self.record_types.contains(name.as_str())) => {
                Ok(format!("Vec<{}>", self.checked_type(item)?))
            }
            _ => checked_type(ty),
        }
    }
    fn borrowed_parameter(&self, expr: &Expr, types: &Types) -> bool {
        matches!(&expr.kind, ExprKind::Ident(name) if self.borrowed_parameters.contains(name.as_str()) && types.is_local(expr))
    }

    fn borrowed_place(&self, expr: &Expr, types: &Types) -> bool {
        self.borrowed_parameter(expr, types)
            || matches!(&expr.kind, ExprKind::Index { expr, .. } if self.borrowed_place(expr, types))
    }

    fn constant(&self, name: &str) -> Result<String> {
        let symbol = ident("k", name)?;
        Ok(if self.owner.is_some() {
            format!("Self::{symbol}")
        } else {
            symbol
        })
    }
}

pub(super) fn expression(e: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if types.operator(e).is_some() || types.conversion(e).is_some() {
        return Err(
            "overloaded operators and conversions are not supported in native lowering".into(),
        );
    }
    let emit = |e| expression(e, types, scope);
    match &e.kind {
        ExprKind::Int(n) if ty(types, e)? == &Type::I32 && i32::try_from(*n).is_ok() => {
            Ok(format!("{n}i32"))
        }
        ExprKind::Float(n) if ty(types, e)? == &Type::F64 && n.is_finite() => {
            Ok(format!("{n:?}f64"))
        }
        ExprKind::Bool(v) => Ok(v.to_string()),
        ExprKind::Ident(name)
            if scope.record_parameters.as_ref().is_some_and(|params| {
                !params.contains(name.as_str()) && scope.fields.contains(name.as_str())
            }) =>
        {
            Ok(format!("self.{}", ident("f", name)?))
        }
        ExprKind::Ident(name) if types.is_local(e) => ident("v", name),
        ExprKind::Ident(name) if scope.constants.contains(name.as_str()) => scope.constant(name),
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if matches!(expr.kind, ExprKind::This) && scope.fields.contains(name.text.as_str()) => {
            Ok(format!("self.{}", ident("f", &name.text)?))
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if scope
            .owner
            .is_some_and(|owner| matches!(&expr.kind, ExprKind::Ident(s) if s == owner))
            && scope.constants.contains(name.text.as_str())
            && !types.is_local(expr) =>
        {
            scope.constant(&name.text)
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if matches!(expr.kind, ExprKind::This)
            && scope.properties.contains(name.text.as_str()) =>
        {
            Ok(format!("self.{}()", ident("ys", &name.text)?))
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if matches!(&expr.kind, ExprKind::Ident(owner) if scope.public_constants.is_some_and(|constants| constants.get(owner.as_str()).is_some_and(|fields| fields.contains(name.text.as_str()))) && !types.is_local(expr))
            && ty(types, e)? == &Type::I32 =>
        {
            let ExprKind::Ident(owner) = &expr.kind else {
                unreachable!()
            };
            Ok(format!("Ys{}::{}", owner, ident("k", &name.text)?))
        }
        ExprKind::Conditional {
            cond,
            then,
            otherwise,
        } => {
            if ty(types, cond)? != &Type::Bool
                || ty(types, then)? != ty(types, otherwise)?
                || ty(types, e)? != ty(types, then)?
            {
                return Err("native conditional requires exact branch types".into());
            }
            checked_type(ty(types, e)?)?;
            Ok(format!(
                "(if {} {{ {} }} else {{ {} }})",
                emit(cond)?,
                emit(then)?,
                emit(otherwise)?
            ))
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => match ty(types, expr)? {
            Type::I32 => Ok(format!("({}).wrapping_neg()", emit(expr)?)),
            Type::F64 => Ok(format!("(-({}))", emit(expr)?)),
            _ => Err("unsupported native negation".into()),
        },
        ExprKind::Unary {
            op: UnOp::Not,
            expr,
        } if ty(types, expr)? == &Type::Bool => Ok(format!("(!({}))", emit(expr)?)),
        ExprKind::Binary { op, left, right } => {
            let kind = ty(types, left)?;
            if ty(types, right)? != kind {
                return Err(
                    "mixed operand types require an explicit conversion in native lowering".into(),
                );
            }
            binary(*op, kind, &emit(left)?, &emit(right)?)
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if name.text == yog_script_ids::members::LENGTH
            && matches!(ty(types, expr)?, Type::Array(_, 1)) =>
        {
            Ok(format!(
                "i32::try_from({}.len()).expect(\"Yog array length\")",
                emit(expr)?
            ))
        }
        ExprKind::Index {
            expr,
            args,
            safe: false,
        } => {
            let [index] = args.as_slice() else {
                return Err("native indexing requires exactly one index".into());
            };
            if !matches!(ty(types, expr)?, Type::Array(_, 1)) || ty(types, index)? != &Type::I32 {
                return Err("native indexing requires a flat numeric array and i32 index".into());
            }
            Ok(format!("{}[({}) as usize]", emit(expr)?, emit(index)?))
        }
        ExprKind::NewArray {
            elem: Some(elem),
            rank: 1,
            sizes,
            init: None,
        } => {
            let [len] = sizes.as_slice() else {
                return Err("native allocation needs one array length".into());
            };
            if ty(types, len)? != &Type::I32 {
                return Err("native array length must be i32".into());
            }
            let kind = scope.decl_type(elem)?;
            if kind.starts_with("Ys") {
                if matches!(len.kind, ExprKind::Int(0)) {
                    return Ok(format!("Vec::<{kind}>::new()"));
                }
                return Err(
                    "native value-record arrays cannot yet contain uninitialized elements".into(),
                );
            }
            let zero = match scalar_decl(elem)?.as_str() {
                "i32" => "0i32",
                "f64" => "0.0f64",
                "bool" => "false",
                _ => return Err("unsupported native array element".into()),
            };
            Ok(format!(
                "vec![{zero}; usize::try_from({}).expect(\"negative Yog array length\")]",
                emit(len)?
            ))
        }
        ExprKind::Call { callee, args } => call(e, callee, args, types, scope),
        _ => Err(format!(
            "unsupported native expression at byte {}",
            e.span.start
        )),
    }
}

/// Only resolved, exact numeric intrinsics and same-class static calls.
fn call(
    expression_node: &Expr,
    callee: &Expr,
    args: &[ast::Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return Err("unsupported native call receiver".into());
    };
    if args
        .iter()
        .any(|arg| arg.name.is_some() || !matches!(arg.pass, None | Some(Pass::In)))
    {
        return Err("unsupported native call arguments".into());
    }
    let arguments = args
        .iter()
        .map(|arg| {
            let value = expression(&arg.value, types, scope)?;
            if arg.pass == Some(Pass::In) {
                if !matches!(ty(types, &arg.value)?, Type::Array(_, 1)) {
                    return Err("native in arguments require a flat array".into());
                }
                Ok(format!("&{value}"))
            } else if scope.borrowed_parameter(&arg.value, types) {
                Err("native borrowed arrays cannot be passed by value".into())
            } else {
                Ok(value)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let result_type = ty(types, expression_node)?;
    if matches!(&expr.kind, ExprKind::Ident(owner) if owner == "Math")
        && !types.is_local(expr)
        && args.iter().all(|arg| arg.pass.is_none())
    {
        return match (name.text.as_str(), args, arguments.as_slice(), result_type) {
            ("Ceiling", [arg], [value], Type::F64) if ty(types, &arg.value)? == &Type::F64 => {
                Ok(format!("({value}).ceil()"))
            }
            ("Max", [a, b], [x, y], Type::I32)
                if ty(types, &a.value)? == &Type::I32 && ty(types, &b.value)? == &Type::I32 =>
            {
                Ok(format!("std::cmp::max({x}, {y})"))
            }
            _ => Err("unsupported native numeric intrinsic".into()),
        };
    }
    let Some(method) = types.method(expression_node) else {
        return Err("native call is not a resolved method".into());
    };
    let receiver = match &expr.kind {
        ExprKind::This if scope.instance_methods.contains(name.text.as_str()) => "self.",
        ExprKind::Ident(owner)
            if !types.is_local(expr)
                && scope.owner == Some(owner.as_str())
                && scope.static_methods.contains(name.text.as_str()) =>
        {
            "Self::"
        }
        _ => return Err("unsupported native call receiver".into()),
    };
    if method.owner.as_deref() != scope.owner
        || method.overload != 0
        || method.rest_from.is_some()
        || method.generics != 0
        || method.extension
        || method.taken.len() != args.len()
        || args
            .iter()
            .zip(&method.taken)
            .any(|(arg, expected)| types.of(&arg.value) != Some(expected))
        || result_type != &method.ret
    {
        return Err("unsupported native resolved call".into());
    }
    Ok(format!(
        "{receiver}{}({})",
        ident("ys", &name.text)?,
        arguments.join(", ")
    ))
}

fn binary(op: BinOp, ty: &Type, l: &str, r: &str) -> Result<String> {
    numeric_type(ty)?;
    let plain = match op {
        BinOp::Eq => "==",
        BinOp::NotEq => "!=",
        BinOp::Lt if *ty != Type::Bool => "<",
        BinOp::LtEq if *ty != Type::Bool => "<=",
        BinOp::Gt if *ty != Type::Bool => ">",
        BinOp::GtEq if *ty != Type::Bool => ">=",
        BinOp::And if *ty == Type::Bool => "&&",
        BinOp::Or if *ty == Type::Bool => "||",
        _ if *ty == Type::I32 => {
            let method = match op {
                BinOp::Add => "wrapping_add",
                BinOp::Sub => "wrapping_sub",
                BinOp::Mul => "wrapping_mul",
                BinOp::Div => "wrapping_div",
                BinOp::Rem => "wrapping_rem",
                _ => return Err("unsupported native integer operator".into()),
            };
            return Ok(format!("({l}).{method}({r})"));
        }
        BinOp::Add if *ty == Type::F64 => "+",
        BinOp::Sub if *ty == Type::F64 => "-",
        BinOp::Mul if *ty == Type::F64 => "*",
        BinOp::Div if *ty == Type::F64 => "/",
        BinOp::Rem if *ty == Type::F64 => "%",
        _ => return Err("unsupported native operator".into()),
    };
    Ok(format!("({l} {plain} {r})"))
}
