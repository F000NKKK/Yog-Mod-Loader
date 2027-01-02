//! Native positional records with transitively immutable Copy payloads.
//! No object identity, escaping references, mutable components or implicit
//! cloning are introduced into this subset. Equality follows the JVM record
//! contract, including canonical NaNs and distinct signed zero.
use std::collections::{BTreeMap, BTreeSet};

use yog_script_analyze::{
    Checked, Type, Types,
    ast::{self, Decl, DeclKind, Expr, ExprKind, MethodBody, Modifier, Param, Pass, TypeKind},
};

use super::{Result, RustSource, emit};

#[derive(Default)]
pub(super) struct Records<'a> {
    pub(super) structs: super::value_struct::Structs<'a>,
    wire_shapes: BTreeMap<&'a str, &'a [Param]>,
    shapes: BTreeMap<&'a str, &'a [Param]>,
    methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    public_static_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    properties: BTreeMap<&'a str, BTreeSet<&'a str>>,
    public_properties: BTreeMap<&'a str, BTreeSet<&'a str>>,
    hashable: BTreeSet<&'a str>,
    equatable: BTreeSet<&'a str>,
    component_layouts: BTreeMap<&'a str, Vec<String>>,
}

impl<'a> Records<'a> {
    pub(super) fn collect(units: impl IntoIterator<Item = &'a Checked>) -> Self {
        let mut pending = BTreeMap::new();
        let mut records = Self::default();
        let mut imported = BTreeSet::new();
        let mut value_structs = Vec::new();
        for unit in units {
            if let Some(decl) = super::single_native_type(unit) {
                value_structs.push((unit, decl));
            }
            if let Some(decl) = super::single_native_type(unit)
                && let DeclKind::Type { body, .. } = &decl.kind
            {
                for member in body {
                    if super::rust_import::declared(member)
                        && let DeclKind::Method(method) = &member.kind
                    {
                        imported.extend(
                            method
                                .params
                                .iter()
                                .filter_map(|p| super::rust_import::record_name(&p.ty)),
                        );
                    }
                }
            }
            if let Some(decl) = super::single_native_type(unit)
                && let Ok((name, params, body)) = shape(decl)
            {
                pending.insert(name, (params, body, &unit.types));
            }
        }
        records.structs.collect(&value_structs);
        for (&name, &(params, body, _)) in &pending {
            // Text records belong only to the non-escaping import ABI until
            // general native reference/value semantics are implemented.
            if imported.contains(name)
                && body.is_empty()
                && params.iter().any(|p| emit::text::written_string(&p.ty))
                && params
                    .iter()
                    .all(|p| super::rust_import::scalar(&p.ty, true).is_ok())
            {
                records.wire_shapes.insert(name, params);
            }
        }
        loop {
            let previous = (
                records.shapes.len(),
                records.hashable.len(),
                records.equatable.len(),
            );
            for (&name, &(params, body, types)) in &pending {
                if params
                    .iter()
                    .all(|p| records.declared_type(&p.ty, types).is_ok())
                {
                    records.shapes.insert(name, params);
                    records.component_layouts.insert(
                        name,
                        params
                            .iter()
                            .map(|p| {
                                records
                                    .declared_type(&p.ty, types)
                                    .expect("validated component")
                            })
                            .collect(),
                    );
                    records.methods.insert(
                        name,
                        body.iter()
                            .filter_map(|member| {
                                if let DeclKind::Method(method) = &member.kind
                                    && member.has(Modifier::Readonly)
                                {
                                    Some(method.name.text.as_str())
                                } else {
                                    None
                                }
                            })
                            .collect(),
                    );
                    records.public_static_methods.insert(
                        name,
                        body.iter()
                            .filter_map(|member| {
                                if let DeclKind::Method(method) = &member.kind
                                    && member.has(Modifier::Static)
                                    && member.has(Modifier::Public)
                                {
                                    Some(method.name.text.as_str())
                                } else {
                                    None
                                }
                            })
                            .collect(),
                    );
                    records.properties.insert(
                        name,
                        body.iter()
                            .filter_map(|member| {
                                computed_property(member).ok().map(|(name, _, _)| name)
                            })
                            .collect(),
                    );
                    records.public_properties.insert(
                        name,
                        body.iter()
                            .filter(|member| member.has(Modifier::Public))
                            .filter_map(|member| {
                                computed_property(member).ok().map(|(name, _, _)| name)
                            })
                            .collect(),
                    );
                    let no_hooks = !body.iter().any(|member| {
                            matches!(&member.kind, DeclKind::Method(method)
                                if equality_hook(&method.name.text))
                                || matches!(&member.kind, DeclKind::Property { name, .. } if equality_hook(&name.text))
                        });
                    if no_hooks && records.proven_components(params, types, false) {
                        records.equatable.insert(name);
                    }
                    if no_hooks && records.proven_components(params, types, true) {
                        records.hashable.insert(name);
                    }
                }
            }
            if previous
                == (
                    records.shapes.len(),
                    records.hashable.len(),
                    records.equatable.len(),
                )
            {
                return records;
            }
        }
    }

    pub(super) fn bind(&self, scope: &mut emit::Scope<'a>) {
        scope.wire_record_shapes.clone_from(&self.wire_shapes);
        scope.record_types.extend(self.shapes.keys().copied());
        scope.value_constructor_shapes.clone_from(&self.shapes);
        scope.record_hashable.clone_from(&self.hashable);
        scope.record_equatable.clone_from(&self.equatable);
        scope
            .value_constructor_layouts
            .clone_from(&self.component_layouts);
        scope
            .record_getters
            .extend(self.shapes.iter().map(|(&name, params)| {
                (
                    name,
                    params
                        .iter()
                        .map(|param| param.name.text.as_str())
                        .chain(
                            self.public_properties
                                .get(name)
                                .into_iter()
                                .flatten()
                                .copied(),
                        )
                        .collect(),
                )
            }));
        scope.value_methods.clone_from(&self.methods);
        scope
            .value_static_methods
            .clone_from(&self.public_static_methods);
        self.structs.bind(scope);
    }

    /// The generated JVM record contract must not be overridden by an
    /// authored equality or hash hook, including inside nested payloads.
    fn proven_components(&self, params: &[Param], types: &Types, hash: bool) -> bool {
        let proven = if hash {
            &self.hashable
        } else {
            &self.equatable
        };
        params.iter().all(|part| {
            if equality_hook(&part.name.text) { return false; }
            if emit::sdk_value::declared(&part.ty, types).is_some() { return !hash && emit::sdk_value::record_equality(&part.ty, types); }
            matches!(&part.ty.kind, TypeKind::Path { path, args }
                if path.len() == 1 && args.is_empty()
                && (yog_script_analyze::builtin_type(&path[0].text).is_some_and(|ty| emit::local_scalar(&ty).is_ok())
                    || proven.contains(path[0].text.as_str())))
        })
    }

    /// Authored positional records already have an exact Copy carrier. Do not
    /// use this for wire-only imports or arbitrary classes.
    pub(super) fn local_value(&self, ty: &ast::Type) -> Option<String> {
        if let Some(layout) = self.structs.layout(ty) {
            return Some(layout);
        }
        let TypeKind::Path { path, args } = &ty.kind else {
            return None;
        };
        (path.len() == 1 && args.is_empty() && self.shapes.contains_key(path[0].text.as_str()))
            .then(|| format!("Ys{}", path[0].text))
    }

    pub(super) fn optional_local_value(&self, ty: &ast::Type) -> Option<String> {
        let TypeKind::Nullable(item) = &ty.kind else {
            return None;
        };
        self.local_value(item)
            .map(|layout| format!("Option<{layout}>"))
    }

    fn declared_type(&self, ty: &ast::Type, types: &Types) -> Result<String> {
        if let Some(layout) = emit::sdk_value::declared(ty, types) {
            return Ok(layout.into());
        }
        match &ty.kind {
            TypeKind::Path { path, args } if path.len() == 1 && args.is_empty() => {
                let name = path[0].text.as_str();
                if let Some(scalar) = yog_script_analyze::builtin_type(name)
                    .and_then(|ty| emit::local_scalar(&ty).ok())
                {
                    Ok(scalar.into())
                } else if self.shapes.contains_key(name) {
                    emit::ident("Ys", name)?;
                    Ok(format!("Ys{name}"))
                } else {
                    Err(format!("unsupported native record component: {name}"))
                }
            }
            _ => Err("native records require immutable scalar or value-record components".into()),
        }
    }

    fn emitted_type(
        &self,
        ty: &ast::Type,
        types: &Types,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        if emit::sdk_value::declared(ty, types).is_some() {
            scope.require_sdk_dependency()?;
        }
        self.declared_type(ty, types)
    }

    fn checked_type(&self, ty: &Type) -> Result<String> {
        if let Some(layout) = emit::sdk_value::layout(ty) {
            return Ok(layout.into());
        }
        match ty {
            Type::Own(name, args) if args.is_empty() && self.shapes.contains_key(name.as_str()) => {
                Ok(format!("Ys{name}"))
            }
            _ => emit::local_scalar(ty).map(str::to_owned),
        }
    }

    pub(super) fn source(
        &self,
        checked: &Checked,
        declaration: &Decl,
        uses_sdk: &'a std::cell::Cell<bool>,
        public_constants: &'a super::PublicConstants<'a>,
    ) -> Result<RustSource> {
        let (name, components, body) = shape(declaration)?;
        if let Some(parts) = self.wire_shapes.get(name) {
            return super::rust_import::record_source(name, parts);
        }
        if !self.shapes.contains_key(name) {
            return Err("native record contains unsupported or recursive components".into());
        }
        let mut layout = String::new();
        let mut args = Vec::new();
        let mut fields = Vec::new();
        let mut methods = String::new();
        let mut names = BTreeSet::new();
        let mut scope = emit::Scope {
            owner: Some(name),
            sdk_dependency: Some(uses_sdk),
            public_constants: Some(public_constants),
            instance_receiver: true,
            readonly_receiver: true,
            ..Default::default()
        };
        self.bind(&mut scope);
        scope
            .properties
            .extend(self.properties.get(name).into_iter().flatten().copied());
        for part in components {
            let member = part.name.text.as_str();
            let field = emit::ident("f", member)?;
            let arg = emit::ident("v", member)?;
            let getter = emit::ident("ys", member)?;
            let kind = self.emitted_type(&part.ty, &checked.types, &scope)?;
            if !names.insert(member) {
                return Err("duplicate native record member".into());
            }
            scope.fields.insert(member);
            layout.push_str(&format!("{field}: {kind},\n"));
            args.push(format!("{arg}: {kind}"));
            fields.push(format!("{field}: {arg}"));
            let hint = if super::Scalar::parse(&part.ty).is_ok() {
                "#[inline]\n"
            } else {
                ""
            };
            methods.push_str(&format!(
                "{hint}pub fn {getter}(&self) -> {kind} {{ self.{field} }}\n"
            ));
        }
        scope
            .static_methods
            .extend(body.iter().filter_map(|member| {
                if let DeclKind::Method(method) = &member.kind
                    && member.has(Modifier::Static)
                {
                    Some(method.name.text.as_str())
                } else {
                    None
                }
            }));
        scope
            .instance_methods
            .extend(self.methods.get(name).into_iter().flatten().copied());
        scope
            .readonly_instance_methods
            .clone_from(&scope.instance_methods);
        for member in body {
            let mut scope = scope.clone();
            if matches!(member.kind, DeclKind::Property { .. }) {
                let (property, ty, value) = computed_property(member)?;
                if !names.insert(property) {
                    return Err("duplicate native record member".into());
                }
                scope.record_parameters = Some(BTreeSet::new());
                methods.push_str(&self.property_source(
                    member,
                    (property, ty, value),
                    checked,
                    &scope,
                )?);
                continue;
            }
            let DeclKind::Method(method) = &member.kind else {
                return Err(
                    "native positional records support only readonly or static value methods and computed getters"
                        .into(),
                );
            };
            if !names.insert(&method.name.text) {
                return Err("duplicate native value member".into());
            }
            methods.push_str(&self.value_method_source(member, method, checked, scope)?);
        }
        // A small scalar record is a value carrier. Make its trivial layout
        // visible across crates, without forcing expansion of nested records.
        let constructor_hint = if components.len() <= 8
            && components
                .iter()
                .all(|part| super::Scalar::parse(&part.ty).is_ok())
        {
            "#[inline]\n"
        } else {
            ""
        };
        let code = format!(
            "#[derive(Clone, Copy)]\n#[allow(non_snake_case)]\npub struct Ys{name} {{\n{layout}}}\n#[allow(non_snake_case, unused_parens)]\nimpl Ys{name} {{\n{constructor_hint}pub fn new({}) -> Self {{ Self {{ {} }} }}\n{methods}}}\n",
            args.join(", "),
            fields.join(", "),
        );
        let mut code = code;
        if self.equatable.contains(name) {
            code.push_str(&self.equality(name, components, &checked.types)?);
        }
        if self.hashable.contains(name) {
            code.push_str(&self.hashing(name, components, &checked.types)?);
        }
        Ok(RustSource::new(code, BTreeMap::new()))
    }

    fn value_method_type(
        &self,
        ty: &ast::Type,
        types: &Types,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        if let Some(layout) = self.structs.layout(ty) {
            return Ok(layout);
        }
        if scope.numerical_types.is_some()
            && let Some(layout) = emit::vector::declared(ty, types)
        {
            scope.require_sdk_dependency()?;
            return Ok(layout.into());
        }
        self.emitted_type(ty, types, scope)
    }

    /// Share signature validation and native naming across inline values.
    /// Immutable records keep expression-only methods; structs use checked bodies.
    pub(super) fn value_method_source<'b>(
        &self,
        member: &Decl,
        method: &'b ast::Method,
        checked: &Checked,
        mut scope: emit::Scope<'b>,
    ) -> Result<String> {
        let is_static = member.has(Modifier::Static);
        let explicit_readonly = member.has(Modifier::Readonly);
        let is_readonly = explicit_readonly
            || (!is_static
                && scope
                    .owner
                    .is_some_and(|owner| scope.readonly_structs.contains(owner)));
        let is_struct = scope
            .owner
            .is_some_and(|name| scope.struct_fields.contains_key(name));
        if (is_static && explicit_readonly)
            || (!is_struct && !is_static && !is_readonly)
            || !member.attributes.is_empty()
            || member.modifiers.iter().any(|m| {
                !matches!(
                    m,
                    Modifier::Static | Modifier::Readonly | Modifier::Public | Modifier::Private
                )
            })
            || method.explicit.is_some()
            || !method.generics.is_empty()
            || !method.constraints.is_empty()
            || method.requires.is_some()
        {
            return Err("unsupported native value method signature".into());
        }
        let ret = method
            .ret
            .as_ref()
            .map(|ret| {
                if is_struct && let Some(layout) = scope.optional_copy_type(ret) {
                    return Ok(layout);
                }
                self.value_method_type(ret, &checked.types, &scope)
            })
            .transpose()?
            .or_else(|| is_struct.then(|| "()".to_owned()))
            .ok_or("native record method requires a result")?;
        let body = method
            .body
            .as_ref()
            .ok_or("native value method requires a body")?;
        scope.record_parameters =
            Some(method.params.iter().map(|p| p.name.text.as_str()).collect());
        let mut params = if is_static {
            if let MethodBody::Expr(value) = body
                && instance_access(value, &scope)
            {
                return Err("native static value method cannot read an instance".into());
            }
            scope.instance_receiver = false;
            scope.readonly_receiver = false;
            scope.fields.clear();
            scope.properties.clear();
            Vec::new()
        } else {
            scope.readonly_receiver = is_readonly;
            vec![if is_readonly { "&self" } else { "&mut self" }.to_owned()]
        };
        for param in &method.params {
            if is_struct && let Some(interface) = scope.interface_parameter(param, &checked.types) {
                params.push(interface?);
                let binding = Types::binding_id(&param.name);
                scope.borrowed_parameters.insert(binding);
                if param.pass == Some(Pass::Ref) {
                    scope.mutable_borrowed_parameters.insert(binding);
                }
                continue;
            }
            if is_struct && matches!(param.pass, Some(Pass::In | Pass::Ref)) {
                if param.extension
                    || param.params
                    || param.lifetime.is_some()
                    || param.default.is_some()
                {
                    return Err("unsupported native value loan parameter".into());
                }
                if let Some(sequence) = scope.readonly_sequence_parameter(param) {
                    params.push(sequence?);
                    scope
                        .borrowed_parameters
                        .insert(Types::binding_id(&param.name));
                    continue;
                }
                params.push(super::inline_value_loan_parameter(
                    param,
                    &checked.types,
                    self,
                    &mut scope,
                )?);
                continue;
            }
            if is_struct
                && let Some(callback) =
                    emit::callbacks::Callback::read(&param.ty, &checked.types, &scope)
            {
                let signature = callback?.bind(param, &mut scope)?;
                params.push(format!(
                    "mut {}: {signature}",
                    emit::ident("v", &param.name.text)?
                ));
                continue;
            }
            check_param(param)?;
            if is_struct && emit::text::written_string(&param.ty) {
                let layout = emit::text::bind_borrowed_parameter(param, &mut scope)?;
                params.push(format!("{}: {layout}", emit::ident("v", &param.name.text)?));
                continue;
            }
            if is_struct && let Some(layout) = scope.optional_value_parameter(param) {
                params.push(format!("{}: {layout}", emit::ident("v", &param.name.text)?));
                continue;
            }
            if is_struct && emit::vector::declared(&param.ty, &checked.types).is_some() {
                scope.vector_locals.insert(Types::binding_id(&param.name));
            }
            params.push(format!(
                "{}: {}",
                emit::ident("v", &param.name.text)?,
                self.value_method_type(&param.ty, &checked.types, &scope)?
            ))
        }
        let inline = if is_static {
            if let MethodBody::Expr(value) = body {
                super::inline_policy::getter_hint(member, value, &checked.types, &scope)
            } else {
                super::inline_policy::hint(member, method, &checked.types, &scope)
            }
        } else {
            super::inline_policy::hint(member, method, &checked.types, &scope)
        };
        let value = if is_struct {
            // Ordinary value methods use the same checked statement emitter as classes.
            // Unlike primary-constructor expressions, local bindings may shadow fields.
            scope.record_parameters = None;
            let mut emitter = emit::Body::new(&checked.types, &scope, &ret);
            match body {
                MethodBody::Block(block) => emitter.block(block)?,
                MethodBody::Expr(expr) => emitter.return_expr(expr)?,
            }
            emitter.code
        } else {
            let MethodBody::Expr(value) = body else {
                return Err("native record method requires an expression body".into());
            };
            if scope.checked_type(
                checked
                    .types
                    .of(value)
                    .ok_or("unchecked native value result")?,
            )? != ret
            {
                return Err("native value method requires an exact result type".into());
            }
            self.expression(value, checked, &scope)?
        };
        let visibility = if member.has(Modifier::Public) {
            "pub "
        } else {
            ""
        };
        Ok(format!(
            "{inline}{visibility}fn {}({}) -> {ret} {{ {value} }}\n",
            emit::ident("ys", &method.name.text)?,
            params.join(", ")
        ))
    }

    fn property_source(
        &self,
        member: &Decl,
        (name, ty, value): (&str, &ast::Type, &Expr),
        checked: &Checked,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        let ret = self.emitted_type(ty, &checked.types, scope)?;
        if self.checked_type(
            checked
                .types
                .of(value)
                .ok_or("unchecked native record property")?,
        )? != ret
        {
            return Err("native record property requires an exact result type".into());
        }
        let inline = super::inline_policy::getter_hint(member, value, &checked.types, scope);
        let expression = self.expression(value, checked, scope)?;
        let visibility = if member.has(Modifier::Public) {
            "pub "
        } else {
            ""
        };
        Ok(format!(
            "{inline}{visibility}fn {}(&self) -> {ret} {{ {expression} }}\n",
            emit::ident("ys", name)?
        ))
    }

    /// The positional components are the complete immutable record state.
    /// Java record equality compares floats by canonical NaN/zero encoding;
    /// the identical relation is reflexive and transitive in the Rust ABI.
    fn equality(&self, name: &str, components: &[Param], types: &Types) -> Result<String> {
        let mut comparisons = Vec::with_capacity(components.len());
        for part in components {
            let field = emit::ident("f", &part.name.text)?;
            let left = format!("self.{field}");
            let right = format!("other.{field}");
            let equal = if matches!(self.declared_type(&part.ty, types)?.as_str(), "f32" | "f64") {
                format!("({})", emit::float_equality(&left, &right))
            } else {
                format!("{left} == {right}")
            };
            comparisons.push(equal);
        }
        let (other, body) = if comparisons.is_empty() {
            ("_", "true".to_owned())
        } else {
            ("other", comparisons.join(" && "))
        };
        Ok(format!(
            "impl PartialEq for Ys{name} {{ #[inline] fn eq(&self, {other}: &Self) -> bool {{ {body} }} }}\nimpl Eq for Ys{name} {{}}\n"
        ))
    }

    /// Hash precisely the same value equivalence classes as Eq, retaining
    /// signed zero and collapsing all NaNs. Bucket hashes are internal;
    /// this is not an implementation of the public JVM GetHashCode result.
    fn hashing(&self, name: &str, components: &[Param], types: &Types) -> Result<String> {
        let mut body = String::new();
        for part in components {
            let field = emit::ident("f", &part.name.text)?;
            let mut value = format!("self.{field}");
            match self.declared_type(&part.ty, types)?.as_str() {
                "f32" => value = emit::key_expression(&Type::F32, &value),
                "f64" => value = emit::key_expression(&Type::F64, &value),
                _ => {}
            }
            body.push_str(&format!("::std::hash::Hash::hash(&{value}, state);"));
        }
        let state = if components.is_empty() { "_" } else { "state" };
        Ok(format!(
            "impl ::std::hash::Hash for Ys{name} {{ #[inline] fn hash<H: ::std::hash::Hasher>(&self, {state}: &mut H) {{ {body} }} }}\n"
        ))
    }

    fn expression(
        &self,
        expr: &Expr,
        checked: &Checked,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        if checked.types.operator(expr).is_some() || checked.types.conversion(expr).is_some() {
            return Err(
                "native record expressions require exact types and built-in operations".into(),
            );
        }
        match &expr.kind {
            ExprKind::Ident(name)
                if scope
                    .record_parameters
                    .as_ref()
                    .is_some_and(|p| p.contains(name.as_str())) =>
            {
                emit::ident("v", name)
            }
            ExprKind::Ident(name) if scope.fields.contains(name.as_str()) => {
                Ok(format!("self.{}", emit::ident("f", name)?))
            }
            ExprKind::Ident(name) if scope.properties.contains(name.as_str()) => {
                emit::expression(expr, &checked.types, scope)
            }
            ExprKind::New { .. }
                if checked.types.of(expr).is_some_and(|ty| {
                    scope.record_name(ty).is_some()
                        || scope.struct_name(ty).is_some()
                        || emit::sdk_value::layout(ty).is_some()
                }) =>
            {
                emit::expression(expr, &checked.types, scope)
            }
            // Delegate scalar expressions to the existing checked native emitter.
            // User-defined record equality, casts and identity are not lowered.
            _ => {
                let kind = checked
                    .types
                    .of(expr)
                    .ok_or("unchecked native record expression")?;
                let scalar = emit::local_scalar(kind).is_ok();
                let projection = matches!(
                    expr.kind,
                    ExprKind::Member { .. } | ExprKind::Call { .. } | ExprKind::This
                ) && (scope.record_name(kind).is_some()
                    || scope.struct_name(kind).is_some()
                    || emit::sdk_value::layout(kind).is_some());
                if !(scalar || projection) {
                    return Err("unsupported native record expression".into());
                }
                emit::expression(expr, &checked.types, scope)
            }
        }
    }
}

/// The primary constructor's components must never become implicit static
/// arguments, even if the checker has retained a component binding.
fn instance_access(expr: &Expr, scope: &emit::Scope<'_>) -> bool {
    let mut found = match &expr.kind {
        ExprKind::This => true,
        ExprKind::Ident(name) => {
            (scope.fields.contains(name.as_str()) || scope.properties.contains(name.as_str()))
                && !scope
                    .record_parameters
                    .as_ref()
                    .is_some_and(|p| p.contains(name.as_str()))
        }
        _ => false,
    };
    expr.each_child(|child| found |= instance_access(child, scope));
    found
}

// A computed accessor must not add hidden state to the positional layout.
fn computed_property(decl: &Decl) -> Result<(&str, &ast::Type, &Expr)> {
    let DeclKind::Property {
        ty,
        name,
        accessors,
        value,
        explicit,
    } = &decl.kind
    else {
        return Err("expected native record property".into());
    };
    let [accessor] = accessors.as_slice() else {
        return Err("native record property requires one computed getter".into());
    };
    if value.is_some()
        || explicit.is_some()
        || !decl.attributes.is_empty()
        || decl
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Public | Modifier::Private | Modifier::Readonly))
        || accessor.private.is_some()
        || accessor.name.text != yog_script_analyze::words::get::WORD.text
        || ast::keeps_value(accessors)
    {
        return Err("native record property requires a computed getter without storage".into());
    }
    let Some(MethodBody::Expr(value)) = &accessor.body else {
        return Err("native record getter requires an expression".into());
    };
    Ok((&name.text, ty, value))
}

fn equality_hook(name: &str) -> bool {
    name.eq_ignore_ascii_case("equals")
        || name.eq_ignore_ascii_case("hashCode")
        || name.eq_ignore_ascii_case("getHashCode")
}

fn check_param(p: &Param) -> Result<()> {
    emit::ident("v", &p.name.text)?;
    if p.extension || p.params || p.pass.is_some() || p.lifetime.is_some() || p.default.is_some() {
        return Err("native value constructors require ordinary positional parameters".into());
    }
    Ok(())
}

fn shape(decl: &Decl) -> Result<(&str, &[Param], &[Decl])> {
    primary_shape(decl, "record")
}

pub(super) fn primary_shape<'a>(
    decl: &'a Decl,
    kind: &str,
) -> Result<(&'a str, &'a [Param], &'a [Decl])> {
    let DeclKind::Type {
        word,
        name,
        header,
        body,
        ..
    } = &decl.kind
    else {
        return Err(format!("expected native {kind}"));
    };
    if word.text != kind
        || !decl.attributes.is_empty()
        || decl.modifiers.iter().any(|m| {
            !matches!(m, Modifier::Public | Modifier::Sealed)
                && !(kind == "struct" && *m == Modifier::Readonly)
        })
        || !header.generics.is_empty()
        || !header.bases.is_empty()
        || !header.constraints.is_empty()
        || !header.has.is_empty()
    {
        return Err(format!(
            "native {kind} requires a plain primary constructor"
        ));
    }
    emit::ident("Ys", &name.text)?;
    let params = header
        .ctor
        .as_deref()
        .ok_or_else(|| format!("native {kind} requires positional parameters"))?;
    for p in params {
        check_param(p)?;
    }
    Ok((&name.text, params, body))
}
