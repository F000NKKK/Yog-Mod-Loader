use std::collections::BTreeSet;

use yog_script_analyze::{
    Type, Types,
    ast::{self, BinOp, Binding, Block, Expr, ExprKind, Stmt, TypeKind, UnOp},
};

use super::{Result, numeric_type};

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

#[derive(Default)]
pub(super) struct Scope<'a> {
    pub owner: Option<&'a str>,
    pub constants: BTreeSet<&'a str>,
    pub fields: BTreeSet<&'a str>,
    pub static_methods: BTreeSet<&'a str>,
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
    if types.is_local(expr)
        || args
            .iter()
            .any(|arg| arg.name.is_some() || arg.pass.is_some())
    {
        return Err("unsupported native call arguments".into());
    }
    let ExprKind::Ident(owner) = &expr.kind else {
        return Err("unsupported native call receiver".into());
    };
    let arguments = args
        .iter()
        .map(|arg| expression(&arg.value, types, scope))
        .collect::<Result<Vec<_>>>()?;
    let result_type = ty(types, expression_node)?;
    if owner == "Math" {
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
    if scope.owner != Some(owner.as_str())
        || method.owner.as_deref() != scope.owner
        || !scope.static_methods.contains(name.text.as_str())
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
        return Err("unsupported native static call".into());
    }
    Ok(format!(
        "Self::{}({})",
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

pub(super) struct Body<'a> {
    types: &'a Types,
    scope: &'a Scope<'a>,
    result: &'a str,
    pub code: String,
}

impl<'a> Body<'a> {
    pub fn new(types: &'a Types, scope: &'a Scope<'a>, result: &'a str) -> Self {
        Self {
            types,
            scope,
            result,
            code: String::new(),
        }
    }

    fn emit(&self, e: &Expr) -> Result<String> {
        expression(e, self.types, self.scope)
    }

    pub fn return_expr(&mut self, e: &Expr) -> Result<()> {
        if self.scope.checked_type(ty(self.types, e)?)? != self.result {
            return Err("native return requires an exact result type".into());
        }
        self.code.push_str(&format!("return {};\n", self.emit(e)?));
        Ok(())
    }

    pub fn block(&mut self, block: &Block) -> Result<()> {
        for statement in &block.stmts {
            self.statement(statement)?;
        }
        Ok(())
    }

    fn enclosed(&mut self, statement: &Stmt) -> Result<()> {
        self.code.push_str("{\n");
        if let Stmt::Block(block) = statement {
            self.block(block)?;
        } else {
            self.statement(statement)?;
        }
        self.code.push_str("}\n");
        Ok(())
    }

    fn statement(&mut self, statement: &Stmt) -> Result<()> {
        match statement {
            Stmt::Local {
                ty: declared,
                binding: Binding::One(name),
                value: Some(value),
                mutable,
            } => {
                let t = ty(self.types, value)?;
                if matches!(t, Type::Array(_, 1))
                    && !matches!(value.kind, ExprKind::NewArray { .. })
                {
                    return Err("aliased local arrays are not supported by native lowering".into());
                }
                let keyword = if *mutable || matches!(t, Type::Array(_, 1)) {
                    "mut "
                } else {
                    ""
                };
                let declared = declared
                    .as_ref()
                    .map(|t| self.scope.decl_type(t))
                    .transpose()?;
                let value_type = self.scope.checked_type(t)?;
                if declared.as_deref().is_some_and(|ty| ty != value_type) {
                    return Err("native local initialization requires an exact type".into());
                }
                let annotation = declared.map(|t| format!(": {t}")).unwrap_or_default();
                self.code.push_str(&format!(
                    "let {keyword}{}{annotation} = {};\n",
                    ident("v", &name.text)?,
                    self.emit(value)?
                ));
            }
            Stmt::Assign { place, op, value } => {
                let t = ty(self.types, place)?;
                if ty(self.types, value)? != t || self.types.assigned(place).is_some() {
                    return Err(
                        "native assignment requires a scalar without implicit conversion".into(),
                    );
                }
                numeric_type(t)?;
                let dest = self.emit(place)?;
                let value = self.emit(value)?;
                let rhs = if let Some(op) = op {
                    binary(*op, t, &dest, &value)?
                } else {
                    value
                };
                self.code.push_str(&format!("{dest} = {rhs};\n"));
            }
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                self.code.push_str(&format!("if {} ", self.emit(cond)?));
                self.enclosed(then)?;
                if let Some(otherwise) = otherwise {
                    self.code.push_str("else ");
                    self.enclosed(otherwise)?;
                }
            }
            Stmt::For {
                init: Some(init),
                cond: Some(cond),
                step: Some(step),
                body,
            } => {
                self.code.push_str("{\n");
                self.statement(init)?;
                self.code
                    .push_str(&format!("while {} {{\n", self.emit(cond)?));
                self.enclosed(body)?;
                self.statement(step)?;
                self.code.push_str("}\n}\n");
            }
            Stmt::Block(block) => {
                self.code.push_str("{\n");
                self.block(block)?;
                self.code.push_str("}\n");
            }
            Stmt::Return(Some(e), _) => self.return_expr(e)?,
            Stmt::Return(None, _) if self.result == "()" => self.code.push_str("return;\n"),
            _ => return Err("unsupported native statement".into()),
        }
        Ok(())
    }
}
