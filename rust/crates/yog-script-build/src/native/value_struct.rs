//! Native inline value structs. Their storage and constructor parameters are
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
    /// Resolve only acyclic value layouts, independently of source order.
    pub(super) fn collect(&mut self, units: &[(&'a Checked, &'a Decl)]) {
        loop {
            let previous = self.shapes.len();
            for &(checked, declaration) in units {
                if let Ok((name, shape)) = shape(self, checked, declaration) {
                    self.shapes.entry(name).or_insert(shape);
                }
            }
            if self.shapes.len() == previous {
                break;
            }
        }
    }

    fn declared(&self, ty: &ast::Type) -> Result<String> {
        if let Some(layout) = self.layout(ty) {
            return Ok(layout);
        }
        scalar(ty).map(str::to_owned)
    }

    fn checked(&self, ty: &Type) -> Result<String> {
        if let Type::Own(name, args) = ty
            && args.is_empty()
            && self.shapes.contains_key(name.as_str())
        {
            return Ok(format!("Ys{name}"));
        }
        emit::local_scalar(ty).map(str::to_owned)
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
                    .map(|p| self.declared(&p.ty).expect("validated struct parameter"))
                    .collect(),
            );
        }
    }

    pub(super) fn source(&self, checked: &Checked, declaration: &Decl) -> Result<RustSource> {
        let (name, _) = shape(self, checked, declaration)?;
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
                self.declared(&p.ty)?
            ));
        }
        let mut scope = emit::Scope {
            record_parameters: Some(shape.params.iter().map(|p| p.name.text.as_str()).collect()),
            ..Default::default()
        };
        self.bind(&mut scope);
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
            layout.push(format!("pub {symbol}: {},", self.declared(&field.ty)?));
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
    Err("native struct requires proven inline value fields and constructor arguments".into())
}

fn shape<'a>(
    structs: &Structs<'a>,
    checked: &Checked,
    decl: &'a Decl,
) -> Result<(&'a str, Shape<'a>)> {
    let (name, params, body) = super::record::primary_shape(decl, "struct")?;
    let parameters: BTreeSet<_> = params.iter().map(|p| p.name.text.as_str()).collect();
    for param in params {
        structs.declared(&param.ty)?;
    }
    let mut fields = BTreeMap::new();
    for member in body {
        let DeclKind::Field(field) = &member.kind else {
            return Err("native value structs require initialized public fields only".into());
        };
        if !member.has(Modifier::Public)
            || member.modifiers.iter().any(|m| *m != Modifier::Public)
            || !member.attributes.is_empty()
            || field.bound.is_some()
            || field.was.is_some()
        {
            return Err("unsupported native value struct field".into());
        }
        let value = field
            .value
            .as_ref()
            .ok_or("native struct field requires an initializer")?;
        let expected = structs.declared(&field.ty)?;
        if checked
            .types
            .of(value)
            .and_then(|ty| structs.checked(ty).ok())
            != Some(expected)
            || !parameter_expression(structs, value, &checked.types, &parameters)
        {
            return Err("native struct initializer requires an exact value expression over its constructor parameters".into());
        }
        emit::ident("f", &field.name.text)?;
        if fields.insert(field.name.text.as_str(), field).is_some() {
            return Err("duplicate native struct field".into());
        }
    }
    Ok((name, Shape { params, fields }))
}

fn parameter_expression(
    structs: &Structs<'_>,
    value: &ast::Expr,
    types: &Types,
    params: &BTreeSet<&str>,
) -> bool {
    if types.operator(value).is_some()
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
        || types
            .of(value)
            .is_none_or(|ty| structs.checked(ty).is_err())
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
        ast::ExprKind::Member {
            expr,
            name,
            safe: false,
        } => {
            let Some(Type::Own(owner, args)) = types.of(expr) else {
                return false;
            };
            if !args.is_empty()
                || structs
                    .shapes
                    .get(owner.as_str())
                    .is_none_or(|s| !s.fields.contains_key(name.text.as_str()))
            {
                return false;
            }
        }
        ast::ExprKind::New { .. } if matches!(types.of(value), Some(Type::Own(name, args)) if args.is_empty() && structs.shapes.contains_key(name.as_str())) =>
            {}
        _ => return false,
    }
    let mut valid = true;
    value.each_child(|child| valid &= parameter_expression(structs, child, types, params));
    valid
}

impl emit::Scope<'_> {
    pub(super) fn is_struct_decl(&self, ty: &ast::Type) -> bool {
        matches!(&ty.kind, TypeKind::Path { path, args }
            if path.len() == 1 && args.is_empty() && self.struct_fields.contains_key(path[0].text.as_str()))
    }

    pub(super) fn struct_place(&self, place: &ast::Expr, types: &Types) -> Option<bool> {
        let receiver = match &place.kind {
            ast::ExprKind::Member { expr, .. } => expr.as_ref(),
            _ => place,
        };
        self.struct_name(types.of(receiver)?)?;
        Some(self.struct_mutable_root(place, types))
    }

    fn struct_mutable_root(&self, place: &ast::Expr, types: &Types) -> bool {
        match &place.kind {
            ast::ExprKind::Ident(_) => types
                .local_binding(place)
                .is_some_and(|binding| self.mutable_struct_locals.contains(&binding)),
            ast::ExprKind::Member {
                expr,
                name,
                safe: false,
            } => {
                let Some(owner) = types.of(expr).and_then(|t| self.struct_name(t)) else {
                    return false;
                };
                self.struct_fields[owner].contains(name.text.as_str())
                    && self.struct_mutable_root(expr, types)
            }
            _ => false,
        }
    }

    pub(super) fn struct_name<'t>(&self, ty: &'t Type) -> Option<&'t str> {
        let Type::Own(name, args) = ty else {
            return None;
        };
        (args.is_empty() && self.struct_fields.contains_key(name.as_str())).then_some(name.as_str())
    }
}
