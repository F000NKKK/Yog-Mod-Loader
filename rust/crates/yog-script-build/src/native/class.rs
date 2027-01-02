//! Native lowering of self-contained classes with owned numeric fields and
//! computed properties. Unsupported reference semantics are rejected.

mod constructor;
pub(super) mod interfaces;
pub(super) use interfaces::source as interface_source;
mod stateful_mod;
pub(super) use stateful_mod::source as mod_source;

use std::collections::{BTreeMap, BTreeSet};

use yog_script_analyze::{
    Checked, CollectionKind,
    ast::{Decl, DeclKind, Field, Indexer, Method, MethodBody, Modifier, Param, Pass, TypeHeader},
};

use super::{
    PublicClassMembers, PublicConstants, Result, RustSource, emit, inline_policy, record::Records,
};
use constructor::Fields;

pub(super) fn source<'a>(
    checked: &'a Checked,
    declaration: &'a Decl,
    records: &Records<'a>,
    public_constants: &'a PublicConstants<'a>,
    classes: &'a PublicClassMembers<'a>,
) -> Result<RustSource> {
    let DeclKind::Type {
        word,
        name,
        value,
        header,
        body,
    } = &declaration.kind
    else {
        return Err("expected native class".into());
    };
    if word.text != "class"
        || name.text == "Math"
        || *value
        || (TypeHeader {
            bases: Vec::new(),
            ..header.clone()
        }) != TypeHeader::default()
        || !declaration.attributes.is_empty()
        || declaration
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Public | Modifier::Sealed))
    {
        return Err(
            "native class requires a non-generic class with supported interface bases".into(),
        );
    }
    emit::ident("Ys", &name.text)?;
    let mut emitter = ClassSource::new(checked, &name.text, records);
    records.bind(&mut emitter.scope);
    emitter.scope.public_constants = Some(public_constants);
    emitter.scope.classes = Some(classes);
    emitter.scope.sdk_dependency = Some(&classes.uses_sdk);
    emitter.collect(body)?;
    if !declaration.has(Modifier::Sealed) && emitter.has_instance_members(body) {
        return Err("native instance classes must be sealed".into());
    }
    let implementations = interfaces::implementations(&emitter, header, body, classes)?;
    let mut output = emitter.render(body)?;
    output.code.push_str(&implementations);
    Ok(output)
}

struct ClassSource<'a, 'r> {
    records: &'r Records<'a>,
    checked: &'a Checked,
    name: &'a str,
    scope: emit::Scope<'a>,
    fields: Fields<'a>,
    constants: String,
}

impl<'a, 'r> ClassSource<'a, 'r> {
    fn new(checked: &'a Checked, name: &'a str, records: &'r Records<'a>) -> Self {
        Self {
            records,
            checked,
            name,
            scope: emit::Scope {
                owner: Some(name),
                numerical_types: Some(&checked.types),
                collections: checked.types.collections(),
                instance_receiver: true,
                ..Default::default()
            },
            fields: Fields::default(),
            constants: String::new(),
        }
    }

    fn collect(&mut self, body: &'a [Decl]) -> Result<()> {
        // Literal constants have no instance initialization order. Make
        // them available before lowering the fields that reference them.
        for member in body {
            if let DeclKind::Field(field) = &member.kind
                && member.has(Modifier::Const)
            {
                self.field(member, field)?;
            }
        }
        for member in body {
            if let DeclKind::Field(field) = &member.kind {
                if !member.has(Modifier::Const) {
                    self.field(member, field)?;
                }
            } else if let DeclKind::Method(method) = &member.kind {
                if member.has(Modifier::Static) {
                    self.scope.static_methods.insert(&method.name.text);
                    if member.has(Modifier::Async) {
                        self.scope.async_static_methods.insert(&method.name.text);
                    }
                } else if method.explicit.is_none() {
                    self.scope.instance_methods.insert(&method.name.text);
                    if member.has(Modifier::Readonly) {
                        self.scope
                            .readonly_instance_methods
                            .insert(&method.name.text);
                    }
                }
            } else if matches!(member.kind, DeclKind::Indexer(_)) {
                if self.scope.own_indexer {
                    return Err("native class supports only one indexer".into());
                }
                self.scope.own_indexer = true;
            } else if let DeclKind::Property {
                name,
                ty,
                accessors,
                value,
                ..
            } = &member.kind
            {
                self.scope.properties.insert(&name.text);
                if accessors.iter().any(|a| a.private.is_some()) {
                    if accessors.iter().any(|a| a.body.is_some()) {
                        return Err(
                            "native private set currently requires an automatic scalar property"
                                .into(),
                        );
                    }
                    let declared = emit::decl_type(ty)?;
                    if !matches!(
                        declared.as_str(),
                        "i32" | "i64" | "u8" | "f32" | "f64" | "bool"
                    ) || !self.scope.fields.insert(&name.text)
                    {
                        return Err(
                            "native private set currently requires an automatic scalar property"
                                .into(),
                        );
                    }
                    self.fields.add_value(
                        &name.text,
                        declared,
                        value.as_ref(),
                        &self.checked.types,
                        &self.scope,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn has_instance_members(&self, body: &[Decl]) -> bool {
        !self.scope.fields.is_empty()
            || body.iter().any(|member| {
                matches!(
                    member.kind,
                    DeclKind::Property { .. } | DeclKind::Ctor(_) | DeclKind::Indexer(_)
                ) || matches!(member.kind, DeclKind::Method(_)) && !member.has(Modifier::Static)
            })
    }

    fn field(&mut self, declaration: &'a Decl, field: &'a Field) -> Result<()> {
        if !declaration.attributes.is_empty() || field.bound.is_some() || field.was.is_some() {
            return Err("unsupported native class field".into());
        }
        if declaration.has(Modifier::Const) {
            if declaration
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Public | Modifier::Private | Modifier::Const))
                || !self.scope.constants.insert(&field.name.text)
            {
                return Err("unsupported native class constant".into());
            }
            let (layout, value) = emit::scalar_constant(field, &self.checked.types, &self.scope)?;
            self.constants.push_str(&format!(
                "{}const {}: {layout} = {value};\n",
                visibility(declaration),
                emit::ident("k", &field.name.text)?,
            ));
            return Ok(());
        }
        if let Some((kind, _)) = self.scope.collections.written(&field.ty)
            && kind != CollectionKind::List
        {
            return Err("native collection fields require owned List storage".into());
        }
        if let Some(storage) = emit::slots::field_storage(field, &self.checked.types, &self.scope) {
            if declaration
                .modifiers
                .iter()
                .any(|m| !matches!(m, Modifier::Private | Modifier::Readonly))
                || !self.scope.fields.insert(&field.name.text)
            {
                return Err("native nullable class slots must be private owned fields".into());
            }
            if declaration.has(Modifier::Readonly) {
                self.scope.readonly_fields.insert(&field.name.text);
            }
            let (declared, initializer) = storage?;
            return self
                .fields
                .add_initialized(&field.name.text, declared, initializer);
        }
        let shared = super::di::injection::field_type(&field.ty, &self.checked.types, &self.scope)?;
        let declared = if let Some(declared) = shared {
            if !declaration.has(Modifier::Private)
                || !declaration.has(Modifier::Readonly)
                || declaration.has(Modifier::Const)
                || field.value.is_some()
            {
                return Err(
                    "native Shared fields must be private readonly constructor dependencies".into(),
                );
            }
            self.scope.host_di_shared_fields.insert(&field.name.text);
            declared
        } else if self
            .scope
            .collections
            .written_dictionary(&field.ty)
            .is_some()
        {
            emit::dictionary::declared_layout(&field.ty, &self.scope)?
        } else if let Some(class) = self.scope.sealed_class_decl(&field.ty) {
            format!("Ys{class}")
        } else if let Some(layout) = emit::sdk_value::declared(&field.ty, &self.checked.types) {
            if !declaration.has(Modifier::Private) {
                return Err("native SDK value fields require private storage".into());
            }
            self.scope.require_sdk_dependency()?;
            layout.into()
        } else if let Some(layout) = emit::vector::declared(&field.ty, &self.checked.types) {
            if !declaration.has(Modifier::Private) {
                return Err("native numerical vector fields require private storage".into());
            }
            self.scope.require_sdk_dependency()?;
            layout.into()
        } else if let Some(layout) = emit::optional_scalar_type(&field.ty) {
            let item = layout
                .strip_prefix("Option<")
                .and_then(|v| v.strip_suffix('>'))
                .ok_or("native nullable scalar field layout")?;
            self.scope
                .optional_scalar_fields
                .insert(&field.name.text, item.to_owned());
            layout
        } else if emit::text::written_string(&field.ty) {
            if !declaration.has(Modifier::Private) || !declaration.has(Modifier::Readonly) {
                return Err("native string fields require private readonly ownership".into());
            }
            "String".into()
        } else {
            self.scope.decl_type(&field.ty)?
        };
        if declaration
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Private | Modifier::Readonly))
            || !self.scope.fields.insert(&field.name.text)
        {
            return Err("native instance fields must be private and owned".into());
        }
        if declaration.has(Modifier::Readonly) {
            self.scope.readonly_fields.insert(&field.name.text);
        }
        self.fields
            .add(field, declared, &self.checked.types, &self.scope)?;
        Ok(())
    }

    fn render(self, body: &'a [Decl]) -> Result<RustSource> {
        let class_name = format!("Ys{}", self.name);
        let mut code = format!(
            "#[allow(non_snake_case)]\npub struct {class_name} {{\n{}}}\n#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]\nimpl {class_name} {{\n{}",
            self.fields.layout, self.constants
        );
        code.push_str(&self.fields.constructor(body, self.checked, &self.scope)?);
        let mut members = BTreeSet::new();
        let mut tasks = super::ready_task::Requirements::default();
        for member in body {
            match &member.kind {
                DeclKind::Field(_) | DeclKind::Ctor(_) => {}
                DeclKind::Method(method) => {
                    if method.explicit.is_some() {
                        continue; // Emitted in the checked declaring trait implementation.
                    }
                    if !members.insert(method.name.text.as_str()) {
                        return Err("native classes do not yet support overloads".into());
                    }
                    code.push_str(&self.method(member, method, &mut tasks)?);
                }
                DeclKind::Property { name, .. } => {
                    if !members.insert(name.text.as_str()) {
                        return Err("duplicate native property".into());
                    }
                    code.push_str(&self.property(member)?);
                }
                DeclKind::Indexer(indexer) => {
                    if !members.insert("get_Item") {
                        return Err("native classes support one indexer".into());
                    }
                    code.push_str(&self.indexer(member, indexer)?);
                }
                _ => return Err("unsupported native class declaration".into()),
            }
        }
        code.push_str("}\n");
        let mut output = RustSource::new(code, BTreeMap::new());
        output.tasks = tasks;
        Ok(output)
    }

    fn method(
        &self,
        declaration: &Decl,
        method: &Method,
        tasks: &mut super::ready_task::Requirements,
    ) -> Result<String> {
        if declaration.has(Modifier::Extern) {
            let code = super::rust_import::render(
                declaration,
                method,
                visibility(declaration),
                &self.scope,
                &self.checked.types,
            )?;
            if let Some(classes) = self.scope.classes {
                classes.uses_sdk.set(true);
            }
            return Ok(code);
        }
        if let Some(code) = super::di::render(
            declaration,
            method,
            &self.checked.types,
            &self.scope,
            visibility(declaration),
        )? {
            if let Some(classes) = self.scope.classes {
                classes.uses_di.set(true);
                if declaration.has(Modifier::Async) {
                    classes.async_di.set(true);
                }
            }
            return Ok(code);
        }
        if declaration.has(Modifier::Async) {
            let mut scope = self.scope.clone();
            scope.instance_receiver = !declaration.has(Modifier::Static);
            scope.readonly_receiver = declaration.has(Modifier::Readonly);
            let (code, requirements) = super::ready_task::render(
                declaration,
                method,
                &self.checked.types,
                &scope,
                visibility(declaration),
                scope.classes.is_some_and(|classes| classes.pending_tasks),
            )?;
            tasks.merge(requirements);
            return Ok(code);
        }
        self.sync_method(declaration, method, None)
    }

    fn sync_method(
        &self,
        declaration: &Decl,
        method: &Method,
        trait_name: Option<&str>,
    ) -> Result<String> {
        if !declaration.attributes.is_empty()
            || declaration.modifiers.iter().any(|m| {
                !matches!(
                    m,
                    Modifier::Public | Modifier::Private | Modifier::Static | Modifier::Readonly
                )
            })
            || (method.explicit.is_some() && trait_name.is_none())
            || !method.generics.is_empty()
            || !method.constraints.is_empty()
            || method.requires.is_some()
        {
            return Err("unsupported native class method signature".into());
        }
        let body = method.body.as_ref().ok_or("native method needs a body")?;
        let (result, method_scope, params) = self.sync_signature(declaration, method)?;
        let mut emitter = emit::Body::new(&self.checked.types, &method_scope, &result);
        match body {
            MethodBody::Block(block) => emitter.block(block)?,
            MethodBody::Expr(expr) => emitter.return_expr(expr)?,
        }
        let hint = inline_policy::hint(declaration, method, &self.checked.types, &method_scope);
        if !method_scope.callbacks.is_empty() {
            return callback_method(
                declaration,
                method,
                &method_scope,
                params,
                &result,
                &emitter.code,
                hint,
            );
        }
        Ok(format!(
            "{hint}{}fn {}({}) -> {result} {{\n{}}}\n",
            if trait_name.is_some() {
                ""
            } else {
                visibility(declaration)
            },
            match trait_name {
                Some(name) => name.to_owned(),
                None => emit::ident("ys", &method.name.text)?,
            },
            params.join(", "),
            emitter.code
        ))
    }

    fn sync_signature(
        &self,
        declaration: &Decl,
        method: &Method,
    ) -> Result<(String, emit::Scope<'a>, Vec<String>)> {
        if method
            .ret
            .as_ref()
            .is_some_and(|ty| self.scope.collections.written(ty).is_some())
        {
            return Err("native collection results are not supported yet".into());
        }
        let result = method
            .ret
            .as_ref()
            .map(|t| {
                if let Some(layout) = emit::sdk_value::declared(t, &self.checked.types)
                    .or_else(|| emit::vector::declared(t, &self.checked.types))
                {
                    self.scope.require_sdk_dependency()?;
                    return Ok(layout.into());
                }
                if emit::text::written_optional_string(t) {
                    return Ok("Option<String>".into());
                }
                self.scope
                    .optional_copy_type(t)
                    .map_or_else(|| self.scope.decl_type(t), Ok)
            })
            .transpose()?
            .unwrap_or_else(|| "()".into());
        let mut method_scope = self.scope.clone();
        method_scope.instance_receiver = !declaration.has(Modifier::Static);
        method_scope.readonly_receiver = declaration.has(Modifier::Readonly);
        method_scope.borrowed_parameters.extend(
            method
                .params
                .iter()
                .filter(|param| matches!(param.pass, Some(Pass::In | Pass::Ref)))
                .map(|param| yog_script_analyze::Types::binding_id(&param.name)),
        );
        method_scope.mutable_borrowed_parameters.extend(
            method
                .params
                .iter()
                .filter(|param| param.pass == Some(Pass::Ref))
                .map(|param| yog_script_analyze::Types::binding_id(&param.name)),
        );
        let mut params = method_parameters(
            &method.params,
            &mut method_scope,
            &self.checked.types,
            Some(self.records),
            declaration.has(Modifier::Private) && !declaration.has(Modifier::Static),
        )?;
        if !declaration.has(Modifier::Static) {
            params.insert(
                0,
                if declaration.has(Modifier::Readonly) {
                    "&self".into()
                } else {
                    "&mut self".into()
                },
            );
        }
        Ok((result, method_scope, params))
    }

    fn property(&self, declaration: &Decl) -> Result<String> {
        let DeclKind::Property {
            ty,
            name,
            accessors,
            value,
            explicit,
        } = &declaration.kind
        else {
            return Err("expected native property".into());
        };
        if accessors.iter().any(|a| a.private.is_some()) {
            if !self.scope.fields.contains(name.text.as_str())
                || accessors.iter().any(|a| a.body.is_some())
            {
                return Err("native private set requires checked private scalar storage".into());
            }
            return Ok(format!(
                "{}fn {}(&self) -> {} {{ self.{} }}\n",
                visibility(declaration),
                emit::ident("ys", &name.text)?,
                emit::decl_type(ty)?,
                emit::ident("f", &name.text)?
            ));
        }
        if value.is_some() || explicit.is_some() || !computed_member(declaration) {
            return Err("native class requires a computed read-only property".into());
        }
        let value = getter(accessors)?;
        // An immutable field's text can be read through the receiver without
        // allocating or exporting ownership. The native lifetime is tied
        // to &self; no arbitrary computed/temporary string is lent.
        if emit::text::written_string(ty) {
            let MethodBody::Expr(expr) = value else {
                return Err("native text getter requires a readonly field".into());
            };
            let field = self
                .scope
                .instance_field(expr, &self.checked.types)
                .filter(|field| self.scope.readonly_fields.contains(field))
                .filter(|_| {
                    self.checked.types.of(expr) == Some(&yog_script_analyze::Type::String)
                        && self.checked.types.conversion(expr).is_none()
                        && self.checked.types.recast(expr).is_none()
                })
                .ok_or("native text getter requires a readonly field")?;
            return Ok(format!(
                "{}fn {}(&self) -> &str {{ self.{}.as_str() }}\n",
                visibility(declaration),
                emit::ident("ys", &name.text)?,
                emit::ident("f", field)?
            ));
        }
        // A readonly collection contract may expose an owned readonly List
        // field, never an owning Vec or an inferred dynamic implementation.
        if matches!(
            self.scope.collections.written(ty),
            Some((CollectionKind::ReadOnlyList, _))
        ) {
            let MethodBody::Expr(expr) = value else {
                return Err("native readonly list getter requires a readonly owned field".into());
            };
            let storage = self.scope.borrowed_type(ty)?;
            let element = storage
                .strip_prefix("Vec<")
                .and_then(|v| v.strip_suffix('>'))
                .ok_or("native readonly list getter requires checked contiguous storage")?;
            let field = self
                .scope
                .instance_field(expr, &self.checked.types)
                .filter(|field| self.scope.readonly_fields.contains(field))
                .filter(|field| self.fields.layout_of(field) == Some(storage.as_str()))
                .filter(|_| {
                    matches!(
                        self.checked
                            .types
                            .of(expr)
                            .and_then(|t| self.scope.collections.checked(t)),
                        Some((CollectionKind::List, _))
                    ) && self.checked.types.conversion(expr).is_none()
                        && self.checked.types.recast(expr).is_none()
                })
                .ok_or("native readonly list getter requires a readonly owned field")?;
            return Ok(format!(
                "{}fn {}(&self) -> &[{element}] {{ self.{}.as_slice() }}\n",
                visibility(declaration),
                emit::ident("ys", &name.text)?,
                emit::ident("f", field)?
            ));
        }
        let result = if let Some(layout) = emit::vector::declared(ty, &self.checked.types) {
            self.scope.require_sdk_dependency()?;
            layout.to_owned()
        } else {
            self.scope.decl_type(ty)?
        };
        self.read_accessor(declaration, &name.text, &result, value, &[])
    }

    fn indexer(&self, declaration: &Decl, indexer: &Indexer) -> Result<String> {
        if !computed_member(declaration)
            || indexer.accessors.iter().any(|a| a.private.is_some())
            || indexer.params.len() != 1
            || emit::decl_type(&indexer.params[0].ty)? != "i32"
        {
            return Err("native indexer requires a single i32 getter".into());
        }
        // The checker records expression types on the synthetic getter method.
        let _ = getter(&indexer.accessors)?;
        let method = indexer.getter().ok_or("native indexer requires a getter")?;
        let value = method
            .body
            .as_ref()
            .ok_or("native indexer requires a computed getter")?;
        self.read_accessor(
            declaration,
            &method.name.text,
            &self.scope.decl_type(&indexer.ty)?,
            value,
            &method.params,
        )
    }

    fn read_accessor(
        &self,
        declaration: &Decl,
        name: &str,
        result: &str,
        value: &MethodBody,
        parameters_list: &[Param],
    ) -> Result<String> {
        if result.starts_with("Vec<") {
            return Err("native getter cannot expose an owned array".into());
        }
        let mut params = parameters(parameters_list, &self.scope)?;
        params.insert(0, "&self".into());
        let mut scope = self.scope.clone();
        scope.readonly_receiver = true;
        let mut emitter = emit::Body::new(&self.checked.types, &scope, result);
        match value {
            MethodBody::Block(block) => emitter.block(block)?,
            MethodBody::Expr(expr) => emitter.return_expr(expr)?,
        }
        let hint = match value {
            MethodBody::Expr(expr) => {
                inline_policy::getter_hint(declaration, expr, &self.checked.types, &scope)
            }
            _ => "",
        };
        Ok(format!(
            "{hint}{}fn {}({}) -> {result} {{\n{}}}\n",
            visibility(declaration),
            emit::ident("ys", name)?,
            params.join(", "),
            emitter.code
        ))
    }
}

fn computed_member(declaration: &Decl) -> bool {
    declaration.attributes.is_empty()
        && declaration
            .modifiers
            .iter()
            .all(|m| matches!(m, Modifier::Public | Modifier::Private | Modifier::Readonly))
}

fn getter(accessors: &[yog_script_analyze::ast::Accessor]) -> Result<&MethodBody> {
    let [accessor] = accessors else {
        return Err("native property requires exactly one computed getter".into());
    };
    let value = accessor
        .body
        .as_ref()
        .ok_or("native getter requires a body")?;
    if accessor.name.text != yog_script_analyze::words::get::WORD.text {
        return Err("native property requires a computed getter".into());
    }
    Ok(value)
}

fn visibility(declaration: &Decl) -> &'static str {
    if declaration.has(Modifier::Public) {
        "pub "
    } else {
        ""
    }
}

fn parameters(params: &[Param], scope: &emit::Scope<'_>) -> Result<Vec<String>> {
    params
        .iter()
        .map(|param| owned_parameter(param, scope))
        .collect()
}

fn owned_parameter(param: &Param, scope: &emit::Scope<'_>) -> Result<String> {
    if scope.collections.written(&param.ty).is_some() {
        return Err("native collections require a borrowed parameter".into());
    }
    if param.extension
        || param.params
        || param.pass.is_some()
        || param.lifetime.is_some()
        || param.default.is_some()
    {
        return Err("unsupported native parameter".into());
    }
    Ok(format!(
        "mut {}: {}",
        emit::ident("v", &param.name.text)?,
        scope.decl_type(&param.ty)?
    ))
}

/// The host-facing signature stays stable. Within the selected native
/// project, forwarding borrows the same generic FnMut type: recursive calls
/// cannot grow a chain of increasingly nested &mut callback types.
pub(super) fn callback_method(
    declaration: &Decl,
    method: &Method,
    scope: &emit::Scope<'_>,
    params: Vec<String>,
    result: &str,
    body: &str,
    hint: &str,
) -> Result<String> {
    let mut borrowed = params.clone();
    let mut generics = Vec::new();
    let mut arguments = Vec::new();
    let offset = usize::from(scope.instance_receiver);
    for (index, parameter) in method.params.iter().enumerate() {
        let local = emit::ident("v", &parameter.name.text)?;
        if let Some(callback) = scope
            .callbacks
            .get(&yog_script_analyze::Types::binding_id(&parameter.name))
        {
            let generic = format!("YogCallback{index}");
            generics.push(format!("{generic}: {}", callback.trait_type()));
            borrowed[index + offset] = format!("{local}: &mut {generic}");
            arguments.push(format!("&mut {local}"));
        } else {
            arguments.push(local);
        }
    }
    let symbol_for = |prefix| match (scope.stateless_mod, scope.classes) {
        (Some(owner), Some(classes)) => classes.flat_symbol(prefix, owner, &method.name.text),
        _ => emit::ident(prefix, &method.name.text),
    };
    let symbol = symbol_for("__yog_callback")?;
    let (receiver, wrapper_visibility, helper_hint) = if scope.stateless_mod.is_some() {
        ("", "pub ", hint)
    } else if scope.instance_receiver {
        ("self.", visibility(declaration), "")
    } else {
        ("Self::", visibility(declaration), "")
    };
    Ok(format!(
        "{hint}{wrapper_visibility}fn {}({}) -> {result} {{\n{receiver}{symbol}({})\n}}\n{helper_hint}fn {symbol}<{}>({}) -> {result} {{\n{body}}}\n",
        symbol_for("ys")?,
        params.join(", "),
        arguments.join(", "),
        generics.join(", "),
        borrowed.join(", "),
    ))
}

fn method_parameters(
    params: &[Param],
    scope: &mut emit::Scope<'_>,
    types: &yog_script_analyze::Types,
    records: Option<&Records<'_>>,
    consuming_classes: bool,
) -> Result<Vec<String>> {
    params
        .iter()
        .map(|param| {
            if let Some(loan) = super::verified_import::borrowed_parameter(param, scope) {
                return loan;
            }
            // Only ordinary method signatures admit authored inline loans.
            // Constructors keep their existing ownership/initialization proof.
            if param.pass == Some(Pass::In)
                && let Some(records) = records
                && super::readonly_value_parameter(param, types, records).is_some()
            {
                if param.extension
                    || param.params
                    || param.lifetime.is_some()
                    || param.default.is_some()
                {
                    return Err("unsupported native value loan parameter".into());
                }
                return super::inline_value_loan_parameter(param, types, records, scope);
            }
            if let Some(callback) = emit::callbacks::Callback::read(&param.ty, types, scope) {
                let signature = callback?.bind(param, scope)?;
                return Ok(format!(
                    "mut {}: {signature}",
                    emit::ident("v", &param.name.text)?
                ));
            }
            if emit::text::written_string(&param.ty) {
                if param.pass == Some(Pass::Move)
                    && !param.extension
                    && !param.params
                    && param.lifetime.is_none()
                    && param.default.is_none()
                {
                    scope
                        .owned_text
                        .insert(yog_script_analyze::Types::binding_id(&param.name));
                    return Ok(format!(
                        "mut {}: String",
                        emit::ident("v", &param.name.text)?
                    ));
                }
                let layout = emit::text::bind_borrowed_parameter(param, scope)?;
                return Ok(format!(
                    "mut {}: {layout}",
                    emit::ident("v", &param.name.text)?
                ));
            }
            if !param.extension
                && !param.params
                && param.lifetime.is_none()
                && param.default.is_none()
                && let Some(layout) = scope.optional_value_parameter(param)
            {
                return Ok(format!(
                    "mut {}: {layout}",
                    emit::ident("v", &param.name.text)?
                ));
            }
            if let Some(layout) = emit::vector::declared(&param.ty, types) {
                if param.pass.is_some()
                    || param.extension
                    || param.params
                    || param.lifetime.is_some()
                    || param.default.is_some()
                {
                    return Err(
                        "native numerical vector requires an ordinary value parameter".into(),
                    );
                }
                scope.require_sdk_dependency()?;
                scope
                    .vector_locals
                    .insert(yog_script_analyze::Types::binding_id(&param.name));
                return Ok(format!(
                    "mut {}: {layout}",
                    emit::ident("v", &param.name.text)?
                ));
            }
            if let Some(layout) = emit::sdk_value::declared(&param.ty, types) {
                if param.pass.is_some()
                    || param.extension
                    || param.params
                    || param.lifetime.is_some()
                    || param.default.is_some()
                {
                    return Err("native SDK value requires an ordinary value parameter".into());
                }
                scope.require_sdk_dependency()?;
                return Ok(format!(
                    "mut {}: {layout}",
                    emit::ident("v", &param.name.text)?
                ));
            }
            method_parameter(param, scope, consuming_classes)
        })
        .collect()
}

fn method_parameter(
    param: &Param,
    scope: &emit::Scope<'_>,
    consuming_classes: bool,
) -> Result<String> {
    if let Some(interface) = scope
        .numerical_types
        .and_then(|types| scope.interface_parameter(param, types))
    {
        return interface;
    }
    if param.pass == Some(Pass::Ref) {
        if !scope
            .mutable_borrowed_parameters
            .contains(&yog_script_analyze::Types::binding_id(&param.name))
            || param.extension
            || param.params
            || param.lifetime.is_some()
            || param.default.is_some()
            || !matches!(
                &param.ty.kind,
                yog_script_analyze::ast::TypeKind::Array { rank: 1, .. }
            )
        {
            return Err(
                "native ref parameters require a fixed-length flat array in a checked method"
                    .into(),
            );
        }
        // Use the canonical scalar layout instead of a second, incomplete
        // width whitelist. The checked ref loan still cannot replace the array.
        let super::WireType::Array(element) = super::WireType::parse(&param.ty)? else {
            return Err("native ref arrays require scalar elements".into());
        };
        return Ok(format!(
            "{}: &mut [{element}]",
            emit::ident("v", &param.name.text)?
        ));
    }
    if param.pass == Some(Pass::Move)
        && matches!(
            scope.collections.written(&param.ty),
            Some((yog_script_analyze::CollectionKind::List, _))
        )
    {
        if param.extension || param.params || param.lifetime.is_some() || param.default.is_some() {
            return Err("unsupported native owned list parameter".into());
        }
        return Ok(format!(
            "mut {}: {}",
            emit::ident("v", &param.name.text)?,
            scope.decl_type(&param.ty)?
        ));
    }
    if param.pass != Some(Pass::In) {
        if let Some(class) = scope.sealed_class_decl(&param.ty) {
            if !consuming_classes
                || param.pass.is_some()
                || param.extension
                || param.params
                || param.lifetime.is_some()
                || param.default.is_some()
            {
                return Err("native class consumption requires a private instance method and an owned parameter".into());
            }
            return Ok(format!(
                "mut {}: Ys{class}",
                emit::ident("v", &param.name.text)?
            ));
        }
        return owned_parameter(param, scope);
    }
    if param.extension || param.params || param.lifetime.is_some() || param.default.is_some() {
        return Err("unsupported native borrowed parameter".into());
    }
    if let Some(class) = scope.sealed_class_decl(&param.ty) {
        return Ok(format!(
            "{}: &Ys{class}",
            emit::ident("v", &param.name.text)?
        ));
    }
    scope.readonly_sequence_parameter(param).unwrap_or_else(|| {
        Err("native in parameters require an array or checked collection".into())
    })
}
