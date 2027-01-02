//! Constructor lowering takes exactly one ownership-safe assignment per field.
//! A Rust struct literal is emitted only after all initialization is proven.

use super::{method_parameter, visibility};
use crate::native::{Result, constructor_symbol, emit};
use std::collections::{BTreeMap, BTreeSet};
use yog_script_analyze::{
    Checked, CollectionKind, Type, Types,
    ast::{Arg, BinOp, Ctor, Decl, DeclKind, Expr, ExprKind, Field, Modifier, Pass, Stmt, UnOp},
};

#[derive(Clone, Default)]
pub(super) struct Fields<'a> {
    pub(super) layout: String,
    kinds: BTreeMap<&'a str, String>,
    initialized: BTreeSet<&'a str>,
    expressions: Vec<String>,
    moved_dependencies: BTreeSet<String>,
}

impl<'a> Fields<'a> {
    pub(super) fn layout_of(&self, name: &str) -> Option<&str> {
        self.kinds.get(name).map(String::as_str)
    }

    pub(super) fn add_initialized(
        &mut self,
        name: &'a str,
        declared: String,
        initializer: String,
    ) -> Result<()> {
        let symbol = emit::ident("f", name)?;
        if !self.initialized.insert(name) || self.kinds.insert(name, declared.clone()).is_some() {
            return Err("duplicate native field initializer".into());
        }
        self.layout.push_str(&format!("{symbol}: {declared},\n"));
        self.expressions.push(format!("{symbol}: {initializer}"));
        Ok(())
    }

    pub(super) fn add(
        &mut self,
        field: &'a Field,
        declared: String,
        types: &Types,
        scope: &emit::Scope<'_>,
    ) -> Result<()> {
        self.add_value(
            &field.name.text,
            declared,
            field.value.as_ref(),
            types,
            scope,
        )
    }

    pub(super) fn add_value(
        &mut self,
        name: &'a str,
        declared: String,
        value: Option<&Expr>,
        types: &Types,
        scope: &emit::Scope<'_>,
    ) -> Result<()> {
        let symbol = emit::ident("f", name)?;
        self.layout.push_str(&format!("{symbol}: {declared},\n"));
        self.kinds.insert(name, declared);
        if let Some(value) = value {
            if !literal(value, types, scope)
                && !fresh_class(value, |arg| {
                    arg.pass.is_none() && literal(&arg.value, types, scope)
                })
            {
                return Err(
                    "native field initializer requires a scalar, constant-sized numeric array or fresh class with proven constant arguments"
                        .into(),
                );
            }
            self.initialize(name, value, types, scope)?;
        }
        Ok(())
    }

    fn initialize(
        &mut self,
        name: &'a str,
        value: &Expr,
        types: &Types,
        scope: &emit::Scope<'_>,
    ) -> Result<()> {
        let declared = self
            .kinds
            .get(name)
            .ok_or("unknown native instance field")?;
        if scope.host_di_shared_fields.contains(name) {
            let (parameter, rendered) =
                super::super::di::injection::initializer(value, types, scope, declared)?;
            if !self.initialized.insert(name)
                || !self.moved_dependencies.insert(parameter.to_owned())
            {
                return Err("native constructor requires exactly one move per dependency".into());
            }
            self.expressions
                .push(format!("{}: {rendered}", emit::ident("f", name)?));
            return Ok(());
        }
        if let Some(layout) = declared
            .strip_prefix("Option<")
            .and_then(|v| v.strip_suffix('>'))
        {
            let rendered = emit::nullable::scalar_value(value, layout, types, scope)?;
            if !self.initialized.insert(name) {
                return Err("native constructor requires single field initialization".into());
            }
            self.expressions
                .push(format!("{}: {rendered}", emit::ident("f", name)?));
            return Ok(());
        }
        let expected = types
            .of(value)
            .ok_or("native constructor value has no checked type")?;
        let actual = if expected == &Type::String && declared == "String" {
            "String".into()
        } else if let Some((key, item)) = scope.collections.dictionary(expected) {
            emit::dictionary::layout(key, item, scope)?
        } else if let Some(class) = scope.class_name(expected) {
            format!("Ys{class}")
        } else {
            scope.checked_type(expected)?
        };
        if actual != *declared || !self.initialized.insert(name) {
            return Err("native constructor requires exact, single field initialization".into());
        }
        if declared == "String" {
            let rendered = if let ExprKind::Move(source) = &value.kind {
                emit::text::move_argument(source, types, scope)?
            } else {
                format!("String::from({})", emit::expression(value, types, scope)?)
            };
            self.expressions
                .push(format!("{}: {rendered}", emit::ident("f", name)?));
            return Ok(());
        }
        let value = if scope.collections.dictionary(expected).is_some() {
            if !matches!(value.kind, ExprKind::New { .. }) {
                return Err(
                    "native dictionary field initialization requires fresh ownership".into(),
                );
            }
            value
        } else if scope.class_name(expected).is_some() {
            if !matches!(value.kind, ExprKind::New { .. }) {
                return Err("native class field initialization requires fresh construction".into());
            }
            value
        } else if matches!(
            scope.collections.checked(expected),
            Some((CollectionKind::List, _))
        ) {
            if let ExprKind::Move(source) = &value.kind {
                let rendered = emit::collections::move_list_argument(source, types, scope)?;
                self.expressions
                    .push(format!("{}: {rendered}", emit::ident("f", name)?));
                return Ok(());
            }
            if !matches!(value.kind, ExprKind::New { .. }) {
                return Err("native list field initialization requires fresh ownership".into());
            }
            value
        } else if declared.starts_with("Vec<") {
            match &value.kind {
                ExprKind::Move(source)
                    if matches!(source.kind, ExprKind::Ident(_))
                        && types.is_local(source)
                        && !scope.borrowed_parameter(source, types) =>
                {
                    source.as_ref()
                }
                ExprKind::NewArray { .. } => value,
                _ => {
                    return Err(
                        "native array field must receive a move or a fresh allocation".into(),
                    );
                }
            }
        } else {
            value
        };
        self.expressions.push(format!(
            "{}: {}",
            emit::ident("f", name)?,
            emit::expression(value, types, scope)?
        ));
        Ok(())
    }

    pub(super) fn constructor(
        &self,
        body: &'a [Decl],
        checked: &Checked,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        let constructors = body
            .iter()
            .filter_map(|decl| match &decl.kind {
                DeclKind::Ctor(ctor) => Some((decl, ctor)),
                _ => None,
            })
            .collect::<Vec<_>>();
        if constructors.is_empty() {
            return Ok(format!(
                "pub fn new() -> Self {{ {} }}\n",
                self.struct_literal()?
            ));
        }
        let mut code = String::new();
        for (index, (decl, ctor)) in constructors.into_iter().enumerate() {
            let mut fields = self.clone();
            code.push_str(&fields.overload(index, decl, ctor, checked, scope)?);
        }
        Ok(code)
    }

    pub(super) fn struct_literal(&self) -> Result<String> {
        if self.initialized.len() != self.kinds.len() {
            return Err("native constructor must initialize every owned field".into());
        }
        Ok(format!("Self {{ {} }}", self.expressions.join(", ")))
    }

    fn overload(
        &mut self,
        index: usize,
        decl: &Decl,
        ctor: &Ctor,
        checked: &Checked,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        if !decl.attributes.is_empty()
            || decl
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Public | Modifier::Private))
            || ctor.chain.is_some()
        {
            return Err("unsupported native constructor signature".into());
        }
        let mut constructor_scope = scope.clone();
        constructor_scope.borrowed_parameters.extend(
            ctor.params
                .iter()
                .filter(|param| param.pass == Some(Pass::In))
                .map(|param| yog_script_analyze::Types::binding_id(&param.name)),
        );
        let mut params = Vec::new();
        for param in &ctor.params {
            if let Some(rendered) = super::super::di::injection::parameter(
                param,
                &checked.types,
                &mut constructor_scope,
            )? {
                params.push(rendered);
            } else if emit::text::written_string(&param.ty)
                || emit::optional_scalar_type(&param.ty).is_some()
                || emit::vector::declared(&param.ty, &checked.types).is_some()
                || emit::sdk_value::declared(&param.ty, &checked.types).is_some()
            {
                params.extend(super::method_parameters(
                    std::slice::from_ref(param),
                    &mut constructor_scope,
                    &checked.types,
                    None,
                    false,
                )?);
            } else {
                params.push(method_parameter(param, &constructor_scope, false)?);
            }
        }
        if !constructor_scope.host_di_owned_parameters.is_empty()
            && self.initialized.len() == self.kinds.len()
        {
            return Err(
                "native Shared constructor inputs must initialize dependency fields".into(),
            );
        }
        let symbol = constructor_symbol(index);
        let visibility = visibility(decl);
        // If a struct is already fully initialized, the body operates on a
        // private fresh receiver. Otherwise retain the strict field-assignment
        // proof before any instance can be constructed or exposed.
        if self.initialized.len() == self.kinds.len() && !ctor.body.stmts.is_empty() {
            let mut emitter = emit::Body::new(&checked.types, &constructor_scope, "()");
            emitter.block(&ctor.body)?;
            let helper = format!("__ys_ctor_body_{index}");
            let arguments = ctor
                .params
                .iter()
                .map(|param| emit::ident("v", &param.name.text))
                .collect::<Result<Vec<_>>>()?
                .join(", ");
            let mut helper_params = vec!["&mut self".into()];
            helper_params.extend(params.iter().cloned());
            return Ok(format!(
                "{visibility}fn {symbol}({}) -> Self {{ let mut instance = {}; instance.{helper}({arguments}); instance }}\nfn {helper}({}) {{\n{} }}\n",
                params.join(", "),
                self.struct_literal()?,
                helper_params.join(", "),
                emitter.code
            ));
        }
        self.assignments(ctor, &checked.types, &constructor_scope)?;
        if self.moved_dependencies.len() != constructor_scope.host_di_owned_parameters.len() {
            return Err("native constructor must store every owned Shared dependency".into());
        }
        // Publish the MIR for small scalar-only value initialization, so the
        // downstream crate can keep the fields in registers. Owned allocations
        // and constructors with preinitialized fields are not eligible.
        let hint = if decl.has(Modifier::Public)
            && !ctor.body.stmts.is_empty()
            && ctor.body.stmts.len() == self.kinds.len()
            && ctor.body.stmts.len() <= 8
            && ctor.params.iter().all(|param| param.pass.is_none()
                && super::super::Scalar::parse(&param.ty).is_ok())
            && ctor.body.stmts.iter().all(|stmt| matches!(stmt, Stmt::Assign { value, .. }
                if checked.types.of(value).is_some_and(|ty| emit::local_scalar(ty).is_ok())
                    && matches!(value.kind, ExprKind::Ident(_) | ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_))))
        {
            "#[inline]\n"
        } else {
            ""
        };
        Ok(format!(
            "{hint}{visibility}fn {symbol}({}) -> Self {{ {} }}\n",
            params.join(", "),
            self.struct_literal()?
        ))
    }

    fn assignments(&mut self, ctor: &Ctor, types: &Types, scope: &emit::Scope<'_>) -> Result<()> {
        for statement in &ctor.body.stmts {
            let Stmt::Assign {
                place,
                op: None,
                value,
            } = statement
            else {
                return Err("native constructor supports direct field initialization only".into());
            };
            let name = scope
                .instance_field(place, types)
                .ok_or("native constructor requires an instance field")?;
            if !constructor_value(value, types, scope) {
                return Err(
                    "native constructor requires an owned initializer without receiver access"
                        .into(),
                );
            }
            let (&name, _) = self
                .kinds
                .get_key_value(name)
                .ok_or("unknown native constructor field")?;
            self.initialize(name, value, types, scope)?;
        }
        Ok(())
    }
}

/// A receiver-independent i32 expression using only checked native
/// constants and built-in integer operations. Reuse normal wrapping
/// emission, so length checking and failure order remain unchanged.
fn constant_i32(value: &Expr, types: &Types, scope: &emit::Scope<'_>) -> bool {
    if types.of(value) != Some(&Type::I32)
        || types.operator(value).is_some()
        || types.conversion(value).is_some()
    {
        return false;
    }
    match &value.kind {
        ExprKind::Int(n) => i32::try_from(*n).is_ok(),
        ExprKind::Ident(_) | ExprKind::Member { .. } => {
            scope.constant_reference(value, types).is_some()
                || scope.declaration_constant(value, types).is_some()
        }
        ExprKind::Unary {
            op: UnOp::Neg | UnOp::BitNot,
            expr,
        } => constant_i32(expr, types, scope),
        ExprKind::Binary {
            op:
                BinOp::Add
                | BinOp::Sub
                | BinOp::Mul
                | BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::BitXor
                | BinOp::Shl
                | BinOp::Shr,
            left,
            right,
        } => constant_i32(left, types, scope) && constant_i32(right, types, scope),
        _ => false,
    }
}

fn literal(value: &Expr, types: &Types, scope: &emit::Scope<'_>) -> bool {
    matches!(
        value.kind,
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Null
    ) || matches!(&value.kind, ExprKind::Str(parts) if parts.iter().all(|part| matches!(part, yog_script_analyze::ast::StrSeg::Text(_))))
        || emit::typed_numeric_literal(value, types).is_some()
        || constant_i32(value, types, scope)
        || matches!(&value.kind, ExprKind::NewArray { sizes, .. } if sizes.iter().all(|size| constant_i32(size, types, scope)))
}

fn fresh_class(value: &Expr, valid: impl Fn(&Arg) -> bool) -> bool {
    matches!(&value.kind, ExprKind::New { ty: Some(_), args, init, items } if init.is_empty() && items.is_empty() && args.as_deref().unwrap_or_default().iter().all(|arg| arg.name.is_none() && valid(arg)))
}

/// Prove arguments cannot access the incomplete receiver. Exact constructor
/// selection and the array transfer itself are checked by normal emission.
fn constructor_argument(arg: &Arg, types: &Types, scope: &emit::Scope<'_>) -> bool {
    let source = match (arg.pass, &arg.value.kind) {
        (Some(Pass::Move), ExprKind::Ident(_)) => &arg.value,
        (None, ExprKind::Move(source)) => source,
        (None, _) => {
            return literal(&arg.value, types, scope)
                || (matches!(arg.value.kind, ExprKind::Ident(_)) && types.is_local(&arg.value));
        }
        _ => return false,
    };
    matches!(source.kind, ExprKind::Ident(_))
        && types.is_local(source)
        && matches!(types.of(source), Some(Type::Array(_, 1)))
        && !scope.borrowed_parameter(source, types)
        && !scope.mutable_borrowed_parameter(source, types)
}

fn constructor_value(value: &Expr, types: &Types, scope: &emit::Scope<'_>) -> bool {
    literal(value, types, scope)
        || fresh_class(value, |arg| constructor_argument(arg, types, scope))
        || matches!(&value.kind, ExprKind::Ident(_) if types.is_local(value))
        || matches!(&value.kind, ExprKind::Move(inner) if matches!(inner.kind, ExprKind::Ident(_)) && types.is_local(inner))
        || matches!(&value.kind, ExprKind::NewArray { sizes, .. } if sizes.iter().all(|size| constant_i32(size, types, scope) || types.is_local(size)))
}
