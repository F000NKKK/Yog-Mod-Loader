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
    types: &'a Types,
    params: &'a [Param],
    fields: BTreeMap<&'a str, &'a Field>,
    readonly_fields: BTreeSet<&'a str>,
    constants: BTreeSet<&'a str>,
    readonly: bool,
    methods: BTreeMap<&'a str, &'a Decl>,
}

impl Shape<'_> {
    fn readonly_method(&self, method: &Decl) -> bool {
        !method.has(Modifier::Static) && (self.readonly || method.has(Modifier::Readonly))
    }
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

    fn declared(&self, ty: &ast::Type, types: &Types) -> Result<String> {
        if let Some(layout) = emit::vector::declared(ty, types) {
            return Ok(layout.into());
        }
        if let Some(layout) = self.layout(ty) {
            return Ok(layout);
        }
        scalar(ty).map(str::to_owned)
    }

    fn checked(&self, ty: &Type, types: &Types) -> Result<String> {
        if let Some(layout) = emit::vector::layout(ty, types) {
            return Ok(layout.into());
        }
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
            if shape.readonly {
                scope.readonly_structs.insert(name);
            }
            scope
                .struct_fields
                .insert(name, shape.fields.keys().copied().collect());
            scope
                .struct_readonly_fields
                .insert(name, shape.readonly_fields.clone());
            scope.value_methods.insert(
                name,
                shape
                    .methods
                    .iter()
                    .filter_map(|(&name, decl)| shape.readonly_method(decl).then_some(name))
                    .collect(),
            );
            scope.mutating_value_methods.insert(
                name,
                shape
                    .methods
                    .iter()
                    .filter_map(|(&name, decl)| {
                        (!decl.has(Modifier::Static) && !shape.readonly_method(decl))
                            .then_some(name)
                    })
                    .collect(),
            );
            scope.value_static_methods.insert(
                name,
                shape
                    .methods
                    .iter()
                    .filter_map(|(&name, decl)| {
                        (decl.has(Modifier::Static) && decl.has(Modifier::Public)).then_some(name)
                    })
                    .collect(),
            );
            scope.value_constructor_shapes.insert(name, shape.params);
            scope.value_constructor_layouts.insert(
                name,
                shape
                    .params
                    .iter()
                    .map(|p| {
                        self.declared(&p.ty, shape.types)
                            .expect("validated struct parameter")
                    })
                    .collect(),
            );
        }
    }

    pub(super) fn source(
        &self,
        checked: &'a Checked,
        declaration: &'a Decl,
        records: &super::record::Records<'a>,
        public_constants: &'a super::PublicConstants<'a>,
        classes: &'a super::PublicClassMembers<'a>,
    ) -> Result<RustSource> {
        let (name, _) = shape(self, checked, declaration)?;
        let shape = self
            .shapes
            .get(name)
            .ok_or("missing checked native struct")?;
        let mut layout = Vec::new();
        let mut params = Vec::new();
        let mut initializers = Vec::new();
        let mut getters = String::new();
        let mut constants = String::new();
        for p in shape.params {
            params.push(format!(
                "{}: {}",
                emit::ident("v", &p.name.text)?,
                self.declared(&p.ty, shape.types)?
            ));
        }
        let mut scope = emit::Scope {
            record_parameters: Some(shape.params.iter().map(|p| p.name.text.as_str()).collect()),
            numerical_types: Some(shape.types),
            sdk_dependency: Some(&classes.uses_sdk),
            ..Default::default()
        };
        records.bind(&mut scope);
        for p in shape.params {
            if emit::vector::declared(&p.ty, shape.types).is_some() {
                scope.require_sdk_dependency()?;
                scope.vector_locals.insert(Types::binding_id(&p.name));
            }
        }
        // Initialization order is authored, even though the lookup map is sorted.
        let DeclKind::Type { body, .. } = &declaration.kind else {
            return Err("expected native struct".into());
        };
        for member in body {
            let DeclKind::Field(field) = &member.kind else {
                continue;
            };
            if member.has(Modifier::Const) {
                let (layout, value) = emit::scalar_constant(field, &checked.types, &scope)?;
                let visibility = if member.has(Modifier::Public) {
                    "pub "
                } else {
                    ""
                };
                constants.push_str(&format!(
                    "{visibility}const {}: {layout} = {value};\n",
                    emit::ident("k", &field.name.text)?,
                ));
                continue;
            }
            let symbol = emit::ident("f", &field.name.text)?;
            let value = field
                .value
                .as_ref()
                .ok_or("native struct field requires an initializer")?;
            if emit::vector::declared(&field.ty, shape.types).is_some() {
                scope.require_sdk_dependency()?;
            }
            let readonly = shape.readonly_fields.contains(field.name.text.as_str());
            let visibility = if member.has(Modifier::Public) && !readonly {
                "pub "
            } else {
                ""
            };
            // A public readonly field is a public read operation, not a mutable
            // Rust place exposed outside the generated module.
            if member.has(Modifier::Public) && readonly {
                let getter = emit::ident("ys", &field.name.text)?;
                let ty = self.declared(&field.ty, shape.types)?;
                getters.push_str(&format!(
                    "#[inline]\npub fn {getter}(&self) -> {ty} {{ self.{symbol} }}\n"
                ));
            }
            layout.push(format!(
                "{visibility}{symbol}: {},",
                self.declared(&field.ty, shape.types)?
            ));
            initializers.push(format!(
                "{symbol}: {},",
                emit::expression(value, &checked.types, &scope)?
            ));
        }
        let mut methods = constants + &getters;
        let mut method_scope = emit::Scope {
            owner: Some(name),
            collections: shape.types.collections(),
            numerical_types: Some(shape.types),
            public_constants: Some(public_constants),
            sdk_dependency: Some(&classes.uses_sdk),
            classes: Some(classes),
            instance_receiver: true,
            readonly_receiver: true,
            ..Default::default()
        };
        records.bind(&mut method_scope);
        method_scope.fields.extend(shape.fields.keys().copied());
        method_scope.constants.clone_from(&shape.constants);
        method_scope
            .readonly_fields
            .clone_from(&shape.readonly_fields);
        method_scope.instance_methods.extend(
            shape
                .methods
                .iter()
                .filter_map(|(&name, decl)| (!decl.has(Modifier::Static)).then_some(name)),
        );
        method_scope.readonly_instance_methods.extend(
            shape
                .methods
                .iter()
                .filter_map(|(&name, decl)| shape.readonly_method(decl).then_some(name)),
        );
        method_scope.static_methods.extend(
            shape
                .methods
                .iter()
                .filter_map(|(&name, decl)| decl.has(Modifier::Static).then_some(name)),
        );
        for member in body {
            if let DeclKind::Method(method) = &member.kind {
                methods.push_str(&records.value_method_source(
                    member,
                    method,
                    checked,
                    method_scope.clone(),
                )?);
            }
        }
        let code = format!(
            "#[derive(Clone, Copy)]\n#[allow(non_snake_case)]\npub struct Ys{name} {{\n{}\n}}\n#[allow(non_snake_case, non_upper_case_globals, unused_parens, unused_variables, unused_labels)]\nimpl Ys{name} {{\npub fn new({}) -> Self {{ Self {{\n{}\n}} }}\n{methods}}}\n",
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
    checked: &'a Checked,
    decl: &'a Decl,
) -> Result<(&'a str, Shape<'a>)> {
    let (name, params, body) = super::record::primary_shape(decl, "struct")?;
    let readonly = decl.has(Modifier::Readonly);
    let parameters: BTreeSet<_> = params.iter().map(|p| p.name.text.as_str()).collect();
    for param in params {
        structs.declared(&param.ty, &checked.types)?;
    }
    let mut fields = BTreeMap::new();
    let mut readonly_fields = BTreeSet::new();
    let mut constants = BTreeSet::new();
    let mut methods = BTreeMap::new();
    for member in body {
        let DeclKind::Field(field) = &member.kind else {
            if let DeclKind::Method(method) = &member.kind {
                if (member.has(Modifier::Static) && member.has(Modifier::Readonly))
                    || methods.insert(method.name.text.as_str(), member).is_some()
                {
                    return Err(
                        "native value struct method requires a unique name and valid receiver"
                            .into(),
                    );
                }
                continue;
            }
            return Err("native value structs require initialized fields or value methods".into());
        };
        if member.has(Modifier::Const) {
            if member
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Public | Modifier::Private | Modifier::Const))
                || (member.has(Modifier::Public) && member.has(Modifier::Private))
                || !member.attributes.is_empty()
                || field.bound.is_some()
                || field.was.is_some()
                || !constants.insert(field.name.text.as_str())
            {
                return Err("unsupported native struct constant".into());
            }
            emit::scalar_constant(field, &checked.types, &emit::Scope::default())?;
            continue;
        }
        if (member.has(Modifier::Public) && member.has(Modifier::Private))
            || member
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Public | Modifier::Private | Modifier::Readonly))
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
        let expected = structs.declared(&field.ty, &checked.types)?;
        if checked
            .types
            .of(value)
            .and_then(|ty| structs.checked(ty, &checked.types).ok())
            != Some(expected)
            || !parameter_expression(structs, value, &checked.types, &parameters)
        {
            return Err("native struct initializer requires an exact value expression over its constructor parameters".into());
        }
        emit::ident("f", &field.name.text)?;
        if readonly || member.has(Modifier::Readonly) {
            readonly_fields.insert(field.name.text.as_str());
        }
        if fields.insert(field.name.text.as_str(), field).is_some() {
            return Err("duplicate native struct field".into());
        }
    }
    if methods
        .keys()
        .any(|name| fields.contains_key(name) || constants.contains(name))
        || fields.keys().any(|name| constants.contains(name))
    {
        return Err("duplicate native value member".into());
    }
    Ok((
        name,
        Shape {
            types: &checked.types,
            params,
            fields,
            readonly_fields,
            constants,
            readonly,
            methods,
        },
    ))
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
            .is_none_or(|ty| structs.checked(ty, types).is_err())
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
    pub(super) fn struct_place(&self, place: &ast::Expr, types: &Types) -> Option<bool> {
        // An implicit scalar field still belongs to the inline struct.
        if self
            .owner
            .is_some_and(|owner| self.struct_fields.contains_key(owner))
            && let Some(field) = self.instance_field(place, types)
        {
            return Some(!self.readonly_receiver && !self.readonly_fields.contains(field));
        }
        let receiver = match &place.kind {
            ast::ExprKind::Member { expr, .. } => expr.as_ref(),
            _ => place,
        };
        self.struct_name(types.of(receiver)?)?;
        Some(self.struct_mutable_root(place, types))
    }

    fn struct_mutable_root(&self, place: &ast::Expr, types: &Types) -> bool {
        if self.instance_receiver
            && let Some(field) = self.instance_field(place, types)
        {
            return !self.readonly_receiver && !self.readonly_fields.contains(field);
        }
        match &place.kind {
            ast::ExprKind::This => self.instance_receiver && !self.readonly_receiver,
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
                    && !self.struct_readonly_fields[owner].contains(name.text.as_str())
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
