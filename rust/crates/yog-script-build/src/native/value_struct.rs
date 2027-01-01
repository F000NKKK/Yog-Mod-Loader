//! Native scalar value structs. Their storage and constructor parameters are
//! distinct: copying a struct copies its fields, never an object identity.
use std::collections::{BTreeMap, BTreeSet};

use yog_script_analyze::{
    Checked, Type, Types,
    ast::{self, Decl, DeclKind, Field, Modifier, Param, TypeKind},
};

use super::{Result, RustSource, emit};

#[derive(Default)]
pub(super) struct Structs<'a> {
    shapes: BTreeMap<&'a str, Shape<'a>>,
}

struct Shape<'a> {
    params: &'a [Param],
    fields: BTreeMap<&'a str, &'a Field>,
}

impl<'a> Structs<'a> {
    pub(super) fn insert(&mut self, checked: &'a Checked, declaration: &'a Decl) {
        if let Ok((name, shape)) = shape(checked, declaration) {
            self.shapes.insert(name, shape);
        }
    }

    pub(super) fn layout(&self, ty: &ast::Type) -> Option<String> {
        let TypeKind::Path { path, args } = &ty.kind else {
            return None;
        };
        let [name] = path.as_slice() else {
            return None;
        };
        (args.is_empty() && self.shapes.contains_key(name.text.as_str()))
            .then(|| format!("Ys{}", name.text))
    }

    pub(super) fn bind(&self, scope: &mut emit::Scope<'a>) {
        for (&name, shape) in &self.shapes {
            scope
                .struct_fields
                .insert(name, shape.fields.keys().copied().collect());
            scope.value_constructor_shapes.insert(name, shape.params);
            scope.value_constructor_layouts.insert(
                name,
                shape
                    .params
                    .iter()
                    .map(|p| scalar(&p.ty).expect("validated struct parameter").into())
                    .collect(),
            );
        }
    }

    pub(super) fn source(&self, checked: &Checked, declaration: &Decl) -> Result<RustSource> {
        let (name, _) = shape(checked, declaration)?;
        let shape = self
            .shapes
            .get(name)
            .ok_or("missing checked native struct")?;
        let mut layout = Vec::new();
        let mut params = Vec::new();
        let mut initializers = Vec::new();
        for p in shape.params {
            params.push(format!(
                "{}: {}",
                emit::ident("v", &p.name.text)?,
                scalar(&p.ty)?
            ));
        }
        let scope = emit::Scope {
            record_parameters: Some(shape.params.iter().map(|p| p.name.text.as_str()).collect()),
            ..Default::default()
        };
        // Initialization order is authored, even though the lookup map is sorted.
        let DeclKind::Type { body, .. } = &declaration.kind else {
            return Err("expected native struct".into());
        };
        for member in body {
            let DeclKind::Field(field) = &member.kind else {
                return Err("expected checked native struct field".into());
            };
            let symbol = emit::ident("f", &field.name.text)?;
            let value = field
                .value
                .as_ref()
                .ok_or("native struct field requires an initializer")?;
            layout.push(format!("pub {symbol}: {},", scalar(&field.ty)?));
            initializers.push(format!(
                "{symbol}: {},",
                emit::expression(value, &checked.types, &scope)?
            ));
        }
        let code = format!(
            "#[derive(Clone, Copy)]\n#[allow(non_snake_case)]\npub struct Ys{name} {{\n{}\n}}\n#[allow(non_snake_case, unused_parens, unused_variables)]\nimpl Ys{name} {{\npub fn new({}) -> Self {{ Self {{\n{}\n}} }}\n}}\n",
            layout.join("\n"),
            params.join(", "),
            initializers.join("\n")
        );
        Ok(RustSource::new(code, BTreeMap::new()))
    }
}

fn scalar(ty: &ast::Type) -> Result<&'static str> {
    if let TypeKind::Path { path, args } = &ty.kind
        && let [name] = path.as_slice()
        && args.is_empty()
        && let Some(ty) = yog_script_analyze::builtin_type(&name.text)
    {
        return emit::local_scalar(&ty);
    }
    Err("native scalar struct requires scalar fields and constructor arguments".into())
}

fn shape<'a>(checked: &Checked, decl: &'a Decl) -> Result<(&'a str, Shape<'a>)> {
    let (name, params, body) = super::record::primary_shape(decl, "struct")?;
    let parameters: BTreeSet<_> = params.iter().map(|p| p.name.text.as_str()).collect();
    for param in params {
        scalar(&param.ty)?;
    }
    let mut fields = BTreeMap::new();
    for member in body {
        let DeclKind::Field(field) = &member.kind else {
            return Err("native scalar structs require initialized public fields only".into());
        };
        if !member.has(Modifier::Public)
            || member.modifiers.iter().any(|m| *m != Modifier::Public)
            || !member.attributes.is_empty()
            || field.bound.is_some()
            || field.was.is_some()
        {
            return Err("unsupported native scalar struct field".into());
        }
        let value = field
            .value
            .as_ref()
            .ok_or("native struct field requires an initializer")?;
        let expected = scalar(&field.ty)?;
        if checked
            .types
            .of(value)
            .and_then(|ty| emit::local_scalar(ty).ok())
            != Some(expected)
            || !parameter_expression(value, &checked.types, &parameters)
        {
            return Err("native struct initializer requires an exact scalar expression over its constructor parameters".into());
        }
        emit::ident("f", &field.name.text)?;
        if fields.insert(field.name.text.as_str(), field).is_some() {
            return Err("duplicate native struct field".into());
        }
    }
    Ok((name, Shape { params, fields }))
}

fn parameter_expression(value: &ast::Expr, types: &Types, params: &BTreeSet<&str>) -> bool {
    if types.operator(value).is_some()
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
        || types
            .of(value)
            .is_none_or(|ty| emit::local_scalar(ty).is_err())
    {
        return false;
    }
    match &value.kind {
        ast::ExprKind::Ident(name) => {
            return params.contains(name.as_str()) && types.is_local(value);
        }
        ast::ExprKind::Int(_)
        | ast::ExprKind::Float(_)
        | ast::ExprKind::Bool(_)
        | ast::ExprKind::Unit { .. }
        | ast::ExprKind::Unary { .. }
        | ast::ExprKind::Binary { .. }
        | ast::ExprKind::Conditional { .. }
        | ast::ExprKind::Cast { .. } => {}
        _ => return false,
    }
    let mut valid = true;
    value.each_child(|child| valid &= parameter_expression(child, types, params));
    valid
}

impl emit::Scope<'_> {
    pub(super) fn is_struct_decl(&self, ty: &ast::Type) -> bool {
        matches!(&ty.kind, TypeKind::Path { path, args }
            if path.len() == 1 && args.is_empty() && self.struct_fields.contains_key(path[0].text.as_str()))
    }

    pub(super) fn struct_place(&self, place: &ast::Expr, types: &Types) -> Option<bool> {
        let (receiver, field) = match &place.kind {
            ast::ExprKind::Member {
                expr,
                name,
                safe: false,
            } => (expr.as_ref(), Some(name.text.as_str())),
            _ => (place, None),
        };
        let owner = self.struct_name(types.of(receiver)?)?;
        if field.is_some_and(|field| !self.struct_fields[owner].contains(field)) {
            return Some(false);
        }
        Some(
            matches!(receiver.kind, ast::ExprKind::Ident(_))
                && types
                    .local_binding(receiver)
                    .is_some_and(|binding| self.mutable_struct_locals.contains(&binding)),
        )
    }

    pub(super) fn struct_name<'t>(&self, ty: &'t Type) -> Option<&'t str> {
        let Type::Own(name, args) = ty else {
            return None;
        };
        (args.is_empty() && self.struct_fields.contains_key(name.as_str())).then_some(name.as_str())
    }
}
