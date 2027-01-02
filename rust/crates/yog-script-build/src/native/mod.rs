//! First native lowering pass: checked, standalone numeric Yog Script.
//! Emits safe Rust and export names, without building a mod or binding JNI.

mod class;
mod di;
mod emit;
mod entrypoint;
mod event;
mod files;
mod import_plan;
mod inline_policy;
mod local_bindings;
mod object_bindings;
mod project;
mod project_imports;
mod provider;
mod ready_task;
mod record;
mod rust_import;
mod sdk_loan;
mod source_map;
mod value_struct;
mod verified_import;
pub use event::Subscription;
pub use files::{lower_paths, lower_paths_with_runtime};
pub use import_plan::NativeImportPlan;
pub use local_bindings::LocalBindings;
pub use object_bindings::{
    NativeObjectConsumer, NativeObjectProxies, NativeObjectUnit, lower_object_providers,
};
pub use project::{
    NativeImportSpec, NativeSource, lower_project, lower_project_with_imports,
    lower_project_with_runtime,
};
pub use project_imports::{DependencyImportSnapshot, JvmImports, ProjectImports};
pub use provider::{Provider, ProviderParameter, Scalar, WireType};
pub use source_map::{SourceAnchor, source_anchors};

use std::collections::{BTreeMap, BTreeSet};

use yog_data::{Atom, Diagnostic};
use yog_script_analyze::{
    Checked, Type,
    ast::{Decl, DeclKind, ExprKind, Method, MethodBody, Modifier, Param, Pass, StrSeg},
};

type Result<T> = std::result::Result<T, String>;
type PublicConstants<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum FlatSymbolKind {
    Method,
    Constant,
}

#[derive(Default)]
struct PublicClassMembers<'a> {
    pending_tasks: bool,
    local_bindings: BTreeSet<&'a str>,
    uses_di: std::cell::Cell<bool>,
    uses_sdk: std::cell::Cell<bool>,
    async_di: std::cell::Cell<bool>,
    declaration_constants: BTreeMap<Vec<String>, (Type, String)>,
    static_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    stateless_mod_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    flat_symbol_conflicts: BTreeSet<(FlatSymbolKind, &'a str)>,
    // Access modes of selected native value loans, keyed by owner and method.
    value_borrows: BTreeMap<(&'a str, &'a str), BTreeMap<usize, Pass>>,
    verified_imports: &'a [NativeImportPlan],
    carriers: Vec<import_plan::Carriers<'a>>,
    object_proxies: Option<&'a NativeObjectProxies>,
    owner_interfaces: Option<&'a BTreeMap<String, String>>,
    local_owners: Option<&'a object_bindings::local::LocalOwners>,
    used_object_factories: std::cell::RefCell<BTreeSet<usize>>,
    used_verified_imports: std::cell::RefCell<BTreeSet<usize>>,
    used_verified_records: std::cell::RefCell<BTreeSet<(usize, String)>>,
    rust_imports: BTreeMap<&'a str, BTreeSet<&'a str>>,
    async_static_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    readonly_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    mutating_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    constructors: BTreeMap<&'a str, Vec<Option<&'a [Param]>>>,
    /// Declaration context for constructor argument layout across files.
    class_types: BTreeMap<&'a str, &'a yog_script_analyze::Types>,
    owned_fields: BTreeMap<&'a str, BTreeSet<&'a str>>,
    properties: BTreeMap<&'a str, BTreeSet<&'a str>>,
    public_indexers: BTreeSet<&'a str>,
    sealed: BTreeSet<&'a str>,
    interfaces: BTreeMap<&'a str, (&'a Checked, &'a Decl)>,
}

impl PublicClassMembers<'_> {
    /// Preserve the existing flat host ABI when unambiguous. Distinct owners
    /// with the same authored member name previously failed native lowering;
    /// give those members separate internal symbols, not an arbitrary winner.
    fn flat_symbol(&self, prefix: &str, owner: &str, name: &str) -> Result<String> {
        let kind = if prefix == "k" {
            FlatSymbolKind::Constant
        } else {
            FlatSymbolKind::Method
        };
        let original = emit::ident(prefix, name)?;
        if !self.flat_symbol_conflicts.contains(&(kind, name)) {
            return Ok(original);
        }
        // Length delimiting avoids collisions between, e.g., A_B.C and A.B_C.
        // The reserved prefix cannot collide with an ordinary ys_/k_ symbol.
        let owner = emit::ident("owner", owner)?;
        Ok(format!(
            "__yog_flat_{prefix}_{}_{owner}_{name}",
            owner.len()
        ))
    }
}

/// Preserve the existing first-constructor API, with distinct symbols for
/// subsequent checked overloads. The ordinal is the checker's overload index.
fn constructor_symbol(index: usize) -> String {
    if index == 0 {
        "new".into()
    } else {
        format!("new_overload_{index}")
    }
}

/// Rust source and the symbols intended for a later host binding.
pub struct RustSource {
    pub code: String,
    pub exports: BTreeMap<String, String>,
    providers: BTreeMap<String, Provider>,
    subscriptions: Vec<Subscription>,
    tasks: ready_task::Requirements,
    runtime_plan: bool,
    requires_di: bool,
    requires_sdk: bool,
    registers_object_owners: bool,
    script_entrypoint: bool,
    fragments: BTreeMap<String, std::ops::Range<usize>>,
}

impl RustSource {
    fn new(code: String, providers: BTreeMap<String, Provider>) -> Self {
        let exports = providers
            .iter()
            .map(|(address, provider)| (address.clone(), provider.symbol.clone()))
            .collect();
        Self {
            code,
            exports,
            providers,
            subscriptions: Vec::new(),
            tasks: ready_task::Requirements::default(),
            runtime_plan: false,
            requires_di: false,
            requires_sdk: false,
            registers_object_owners: false,
            script_entrypoint: false,
            fragments: BTreeMap::new(),
        }
    }

    fn finish(mut self) -> Self {
        let mut prefix = 0;
        if self.runtime_plan {
            let plan = self.tasks.scheduler_plan();
            prefix += plan.len();
            self.code.insert_str(0, &plan);
        }
        if self.tasks.ready {
            prefix += ready_task::PRELUDE.len();
            self.code.insert_str(0, ready_task::PRELUDE);
        }
        for range in self.fragments.values_mut() {
            range.start += prefix;
            range.end += prefix;
        }
        self
    }

    /// The generated unit uses the published runtime task ABI.
    pub fn requires_runtime(&self) -> bool {
        self.runtime_plan
    }

    /// The generated unit uses the published host dependency injection API.
    pub fn requires_di(&self) -> bool {
        self.requires_di
    }

    /// Native functions call the actual SDK, even without subscriptions.
    pub fn requires_sdk(&self) -> bool {
        self.requires_sdk
    }

    /// The native unit exports checked authored instance routes and lease lifetime.
    pub fn registers_object_owners(&self) -> bool {
        self.registers_object_owners
    }

    /// The canonical authored entry point has the checked SDK lifecycle contract.
    pub fn script_entrypoint(&self) -> bool {
        self.script_entrypoint
    }

    /// Shared code preceding the first authored fragment of a project.
    /// The standalone API still returns a flat compilation unit, while the
    /// project compiler can include each actual fragment at crate scope.
    pub fn prelude(&self) -> &str {
        let start = self
            .fragments
            .values()
            .map(|range| range.start)
            .min()
            .unwrap_or(self.code.len());
        &self.code[..start]
    }

    /// Exact per-source slices of the linked compilation unit (without
    /// shared prelude or host registration glue). Include at crate scope
    /// rather than declaring separate Rust modules, to preserve the ABI.
    pub fn fragments(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fragments
            .iter()
            .map(|(name, range)| (name.as_str(), &self.code[range.clone()]))
    }

    /// Native event subscriptions, in authored order.
    pub fn subscriptions(&self) -> &[Subscription] {
        &self.subscriptions
    }

    /// The typed, JVM-compatible request and reply contract of every provider.
    pub fn providers(&self) -> &BTreeMap<String, Provider> {
        &self.providers
    }
}

/// Lower a self-contained file. Unsupported syntax fails before publishing any source.
pub fn lower(name: &str, text: &str) -> std::result::Result<RustSource, Vec<Diagnostic>> {
    lower_project(&[NativeSource { name, text }])
}

fn native_error(name: &str, detail: impl std::fmt::Display) -> Vec<Diagnostic> {
    vec![Diagnostic::error(Atom::new(yog_ids::script_problem::NOT_COMPILED), detail).in_file(name)]
}

/// A checked import changes resolution, never the generated storage layout.
fn is_native_import(decl: &Decl) -> bool {
    matches!(
        &decl.kind,
        DeclKind::Using {
            global: false,
            statics: false,
            ..
        } | DeclKind::Alias { .. }
    )
}

/// Scope-qualified names are checked by the analyzer; native interfaces keep
/// the same canonical identity even when a file uses a short alias.
fn interface_declaration_name(checked: &Checked, declaration: &Decl) -> Option<String> {
    let DeclKind::Type { word, name, .. } = &declaration.kind else {
        return None;
    };
    if word.text != "interface" {
        return None;
    }
    let mut namespace = Vec::new();
    for decl in &checked.file.decls {
        if std::ptr::eq(decl, declaration) {
            break;
        }
        if let DeclKind::Namespace { path, body: None } = &decl.kind {
            namespace = path.iter().map(|n| n.text.as_str()).collect();
        }
    }
    namespace.push(&name.text);
    Some(namespace.join("."))
}

fn single_native_type(checked: &Checked) -> Option<&Decl> {
    let has_namespace = checked
        .file
        .decls
        .iter()
        .any(|decl| matches!(decl.kind, DeclKind::Namespace { body: None, .. }));
    let mut declarations = checked.file.decls.iter().filter(|decl| {
        !is_native_import(decl) && !matches!(decl.kind, DeclKind::Namespace { body: None, .. })
    });
    let declaration = declarations.next()?;
    if declarations.next().is_none()
        && matches!(declaration.kind, DeclKind::Type { .. })
        && (!has_namespace
            || matches!(&declaration.kind, DeclKind::Type { word, .. } if word.text == "interface"))
    {
        Some(declaration)
    } else {
        None
    }
}

/// State-bearing mods emit a scoped Rust instance rather than flat functions.
fn stateful_mod(body: &[Decl]) -> bool {
    body.iter().any(|decl| match &decl.kind {
        DeclKind::Field(_) => !decl.has(Modifier::Const),
        DeclKind::Method(_) => !decl.has(Modifier::Static),
        DeclKind::Property { .. } => true,
        _ => false,
    })
}

fn source<'a>(
    checked: &'a Checked,
    records: &record::Records<'a>,
    public_constants: &'a PublicConstants<'a>,
    classes: &'a PublicClassMembers<'a>,
) -> Result<RustSource> {
    if let Some(decl) = single_native_type(checked) {
        if matches!(&decl.kind, DeclKind::Type { word, .. } if word.text == "struct") {
            return records
                .structs
                .source(checked, decl, records, public_constants, classes);
        }
        if matches!(&decl.kind, DeclKind::Type { word, .. } if word.text == "record") {
            return records.source(checked, decl, &classes.uses_sdk);
        }
        if matches!(&decl.kind, DeclKind::Type { word, .. } if word.text == "interface") {
            return class::interface_source(checked, decl, records, public_constants, classes);
        }
        return class::source(checked, decl, records, public_constants, classes);
    }
    let mut scope = emit::Scope {
        collections: checked.types.collections(),
        ..Default::default()
    };
    // Export signatures remain numeric wire values. Internally the same
    // checked, owned models available to a class may be used by a provider.
    records.bind(&mut scope);
    scope.public_constants = Some(public_constants);
    scope.classes = Some(classes);
    scope.sdk_dependency = Some(&classes.uses_sdk);
    let mut code = String::new();
    let mut providers = BTreeMap::new();
    let mut mods = checked
        .file
        .decls
        .iter()
        .filter(|decl| !is_native_import(decl));
    let Some(Decl {
        kind: DeclKind::Mod { name, body },
        attributes,
        modifiers,
        ..
    }) = mods.next()
    else {
        return Err("native lowering currently requires one numeric mod".into());
    };
    if mods.next().is_some()
        || !attributes.is_empty()
        || !modifiers.is_empty()
        || name.text == "Math"
    {
        return Err("native lowering currently requires one unmodified numeric mod".into());
    }
    if stateful_mod(body) {
        return class::mod_source(
            checked,
            &name.text,
            body,
            records,
            public_constants,
            classes,
        );
    }
    scope.host_services = Some(&classes.uses_sdk);
    scope.stateless_mod = Some(&name.text);
    scope.static_methods.extend(
        body.iter()
            .filter_map(|decl| stateless_callable(decl, &checked.types, records, classes))
            .map(|method| method.name.text.as_str()),
    );

    for decl in body {
        if let DeclKind::Field(field) = &decl.kind {
            if decl.modifiers.as_slice() != [Modifier::Const]
                || !decl.attributes.is_empty()
                || field.bound.is_some()
                || field.was.is_some()
                || !scope.constants.insert(field.name.text.as_str())
            {
                return Err("unsupported native mod constant".into());
            }
            let (layout, value) = emit::scalar_constant(field, &checked.types, &scope)?;
            code.push_str(&format!(
                "#[allow(non_upper_case_globals)]\nconst {}: {layout} = {value};\n",
                classes.flat_symbol("k", &name.text, &field.name.text)?,
            ));
        }
    }
    let events = event::Events::read(body, checked, &name.text, None)?;
    let mut functions = BTreeSet::new();
    for decl in body {
        if matches!(decl.kind, DeclKind::Field(_) | DeclKind::Ctor(_)) {
            continue;
        }
        let DeclKind::Method(method) = &decl.kind else {
            return Err(
                "native lowering supports only constants and static numeric functions".into(),
            );
        };
        let symbol = classes.flat_symbol("ys", &name.text, &method.name.text)?;
        if !functions.insert(symbol.clone()) {
            return Err(format!(
                "native lowering does not yet support overloads: {}",
                method.name.text
            ));
        }
        let (body, ret) = signature(decl, method, &checked.types, records, classes)?;
        let mut method_scope = scope.clone();
        if method.ret.as_ref().is_some_and(|ty| {
            emit::sdk_value::declared(ty, &checked.types).is_some()
                || emit::vector::declared(ty, &checked.types).is_some()
        }) {
            method_scope.require_sdk_dependency()?;
        }
        let params = if let Some(event) = events.handler(&method.name.text) {
            if method.params.len() != 1 || ret != "()" || !decl.attributes.is_empty() {
                return Err(
                    "native event handler must have one payload and no provider attributes".into(),
                );
            }
            method_scope.native_event_parameter = Some((
                yog_script_analyze::Types::binding_id(&method.params[0].name),
                event,
            ));
            event::projected_parameters(event)?
        } else {
            method
                .params
                .iter()
                .map(|p| {
                    if let Some(interface) = method_scope.interface_parameter(p, &checked.types) {
                        let binding = yog_script_analyze::Types::binding_id(&p.name);
                        method_scope.borrowed_parameters.insert(binding);
                        if p.pass == Some(Pass::Ref) {
                            method_scope.mutable_borrowed_parameters.insert(binding);
                        }
                        return interface;
                    }
                    if p.pass == Some(Pass::In)
                        && let Some(loan) =
                            verified_import::borrowed_parameter(p, &mut method_scope)
                    {
                        return loan;
                    }
                    if flat_sequence_loan(p)
                        && let Some(sequence) = method_scope.readonly_sequence_parameter(p)
                    {
                        method_scope
                            .borrowed_parameters
                            .insert(yog_script_analyze::Types::binding_id(&p.name));
                        return sequence;
                    }
                    if matches!(p.pass, Some(Pass::In | Pass::Ref)) {
                        return inline_value_loan_parameter(
                            p,
                            &checked.types,
                            records,
                            &mut method_scope,
                        );
                    }
                    if let Some(layout) = emit::vector::declared(&p.ty, &checked.types) {
                        if !decl.attributes.is_empty() {
                            return Err("native provider parameters require a wire layout".into());
                        }
                        method_scope.require_sdk_dependency()?;
                        method_scope
                            .vector_locals
                            .insert(yog_script_analyze::Types::binding_id(&p.name));
                        return Ok(format!("mut {}: {layout}", emit::ident("v", &p.name.text)?));
                    }
                    let ty =
                        match emit::callbacks::Callback::read(&p.ty, &checked.types, &method_scope)
                        {
                            Some(callback) => callback?.bind(p, &mut method_scope)?,
                            None if emit::text::written_string(&p.ty) => {
                                method_scope
                                    .borrowed_text
                                    .insert(yog_script_analyze::Types::binding_id(&p.name));
                                "&str".into()
                            }
                            None => match if decl.attributes.is_empty() {
                                method_scope.optional_value_parameter(p)
                            } else {
                                emit::optional_scalar_parameter(p, &mut method_scope)
                            } {
                                Some(layout) => layout,
                                None => {
                                    if let Some(layout) =
                                        emit::sdk_value::declared(&p.ty, &checked.types)
                                    {
                                        if !decl.attributes.is_empty() {
                                            return Err(
                                                "native provider parameters require a wire layout"
                                                    .into(),
                                            );
                                        }
                                        method_scope.require_sdk_dependency()?;
                                        layout.into()
                                    } else if let Some(layout) = records.local_value(&p.ty) {
                                        if !decl.attributes.is_empty() {
                                            return Err(
                                                "native provider parameters require a wire layout"
                                                    .into(),
                                            );
                                        }
                                        layout
                                    } else {
                                        emit::decl_type(&p.ty)?
                                    }
                                }
                            },
                        };
                    Ok(format!("mut {}: {ty}", emit::ident("v", &p.name.text)?))
                })
                .collect::<Result<Vec<_>>>()?
        };
        if let Some(address) = address(decl)?
            && providers
                .insert(address, Provider::read(symbol.clone(), method)?)
                .is_some()
        {
            return Err("duplicate native export address".into());
        }
        let mut emitter = emit::Body::new(&checked.types, &method_scope, &ret);
        match body {
            MethodBody::Block(block) => emitter.block(block)?,
            MethodBody::Expr(expr) => emitter.return_expr(expr)?,
        }
        let hint = "#[allow(non_snake_case, unused_mut, unused_parens, unused_labels)]\n";
        if method_scope.callbacks.is_empty() {
            code.push_str(&format!(
                "{hint}pub fn {symbol}({}) -> {ret} {{\n{}}}\n",
                params.join(", "),
                emitter.code
            ));
        } else {
            code.push_str(&class::callback_method(
                decl,
                method,
                &method_scope,
                params,
                &ret,
                &emitter.code,
                hint,
            )?);
        }
    }
    if functions.is_empty() {
        return Err("native lowering needs at least one numeric function".into());
    }
    let mut output = RustSource::new(code, providers);
    output.subscriptions = events.finish();
    for subscription in &mut output.subscriptions {
        let method = subscription
            .symbol
            .strip_prefix("ys_")
            .ok_or("invalid stateless event symbol")?;
        subscription.symbol = classes.flat_symbol("ys", &name.text, method)?;
    }
    Ok(output)
}

/// Direct mod-to-mod calls use scalar and immutable Copy values, borrowed
/// text parameters and owned optional text results; callbacks may only be
/// borrowed by another checked synchronous native function and never escape.
fn stateless_callable<'a>(
    decl: &'a Decl,
    types: &yog_script_analyze::Types,
    records: &record::Records<'_>,
    classes: &PublicClassMembers<'_>,
) -> Option<&'a Method> {
    let scope = emit::Scope {
        classes: Some(classes),
        sdk_dependency: Some(&classes.uses_sdk),
        ..Default::default()
    };
    let DeclKind::Method(method) = &decl.kind else {
        return None;
    };
    if !decl.attributes.is_empty()
        || signature(decl, method, types, records, classes).is_err()
        || method.ret.as_ref().is_some_and(|ty| {
            !stateless_scalar(ty)
                && emit::sdk_value::declared(ty, types).is_none()
                && emit::vector::declared(ty, types).is_none()
                && records.local_value(ty).is_none()
                && !emit::text::written_optional_string(ty)
                && emit::optional_scalar_type(ty).is_none()
                && records.optional_local_value(ty).is_none()
        })
        || method.params.iter().any(|p| {
            !stateless_scalar(&p.ty)
                && emit::sdk_value::declared(&p.ty, types).is_none()
                && emit::vector::declared(&p.ty, types).is_none()
                && records.local_value(&p.ty).is_none()
                && records.optional_local_value(&p.ty).is_none()
                && emit::optional_scalar_type(&p.ty).is_none()
                && verified_import::readonly_parameter(p, &classes.carriers).is_none()
                && !flat_sequence_loan(p)
                && !scope
                    .interface_parameter(p, types)
                    .is_some_and(|result| result.is_ok())
                && !emit::text::written_string(&p.ty)
                && !emit::text::written_optional_string(&p.ty)
                && !emit::callbacks::Callback::read(&p.ty, types, &emit::Scope::default())
                    .is_some_and(|signature| signature.is_ok())
        })
    {
        return None;
    }
    Some(method)
}

fn stateless_scalar(ty: &yog_script_analyze::ast::Type) -> bool {
    emit::local_only_type(ty).is_some() || matches!(WireType::parse(ty), Ok(WireType::Scalar(_)))
}

/// Stateless native modules may lend the same flat scalar storage as
/// ordinary methods; no array owner or provider wire argument is created.
fn flat_sequence_loan(param: &Param) -> bool {
    param.pass == Some(Pass::In)
        && matches!(&param.ty.kind, yog_script_analyze::ast::TypeKind::Array { item, rank: 1 } if stateless_scalar(item))
}

/// A stateless readonly parameter loans only a proven Copy carrier. It
/// cannot be a mutable/reference-bearing object or a provider wire argument.
fn readonly_value_parameter(
    param: &Param,
    types: &yog_script_analyze::Types,
    records: &record::Records<'_>,
) -> Option<String> {
    emit::sdk_value::declared(&param.ty, types)
        .map(str::to_owned)
        .or_else(|| records.local_value(&param.ty))
}

/// Bind a checked inline value loan to the original Rust storage. The same
/// parameter and access-mode rules serve stateless mods and value methods.
fn inline_value_loan_parameter(
    param: &Param,
    types: &yog_script_analyze::Types,
    records: &record::Records<'_>,
    scope: &mut emit::Scope<'_>,
) -> Result<String> {
    let name = emit::ident("v", &param.name.text)?;
    let binding = yog_script_analyze::Types::binding_id(&param.name);
    match param.pass {
        Some(Pass::Ref) => {
            let layout = records
                .structs
                .layout(&param.ty)
                .ok_or("native ref parameter requires a checked inline struct")?;
            scope.mutable_value_borrows.insert(binding);
            scope.mutable_struct_locals.insert(binding);
            Ok(format!("{name}: &mut {layout}"))
        }
        Some(Pass::In) => {
            let layout = readonly_value_parameter(param, types, records)
                .ok_or("native in parameter requires a checked inline value")?;
            if emit::sdk_value::declared(&param.ty, types).is_some() {
                scope.require_sdk_dependency()?;
            }
            scope.borrowed_values.insert(binding);
            Ok(format!("{name}: &{layout}"))
        }
        _ => Err("native inline value loan needs in or ref".into()),
    }
}

fn signature<'a>(
    decl: &Decl,
    method: &'a Method,
    types: &yog_script_analyze::Types,
    records: &record::Records<'_>,
    classes: &PublicClassMembers<'_>,
) -> Result<(&'a MethodBody, String)> {
    let scope = emit::Scope {
        classes: Some(classes),
        sdk_dependency: Some(&classes.uses_sdk),
        ..Default::default()
    };
    if !decl.has(Modifier::Static)
        || decl
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Static | Modifier::Public | Modifier::Private))
        || method.explicit.is_some()
        || !method.generics.is_empty()
        || !method.constraints.is_empty()
        || method.requires.is_some()
        || method.params.iter().any(|p| {
            p.extension
                || p.params
                || (p.pass.is_some()
                    && (!decl.attributes.is_empty()
                        || match p.pass {
                            Some(Pass::In) => {
                                !flat_sequence_loan(p)
                                    && readonly_value_parameter(p, types, records).is_none()
                                    && verified_import::readonly_parameter(p, &classes.carriers)
                                        .is_none()
                                    && !scope
                                        .interface_parameter(p, types)
                                        .is_some_and(|result| result.is_ok())
                            }
                            Some(Pass::Ref) => {
                                records.structs.layout(&p.ty).is_none()
                                    && !scope
                                        .interface_parameter(p, types)
                                        .is_some_and(|result| result.is_ok())
                            }
                            _ => true,
                        }))
                || p.lifetime.is_some()
                || p.default.is_some()
        })
    {
        return Err(format!(
            "unsupported native signature: {}",
            method.name.text
        ));
    }
    let body = method.body.as_ref().ok_or("native function needs a body")?;
    let ret = method.ret.as_ref().map_or_else(
        || Ok("()".into()),
        |ty| {
            if decl.attributes.is_empty() && emit::text::written_optional_string(ty) {
                return Ok("Option<String>".into());
            }
            if let Some(result) = emit::optional_scalar_type(ty) {
                return Ok(result);
            }
            if decl.attributes.is_empty()
                && let Some(result) = records.optional_local_value(ty)
            {
                return Ok(result);
            }
            if decl.attributes.is_empty()
                && let Some(layout) = emit::sdk_value::declared(ty, types)
                    .or_else(|| emit::vector::declared(ty, types))
            {
                return Ok(layout.into());
            }
            if decl.attributes.is_empty()
                && let Some(layout) = records.local_value(ty)
            {
                return Ok(layout);
            }
            emit::decl_type(ty)
        },
    )?;
    Ok((body, ret))
}

fn address(decl: &Decl) -> Result<Option<String>> {
    let attr = match decl.attributes.as_slice() {
        [] => return Ok(None),
        [attr]
            if attr
                .path
                .iter()
                .map(|n| n.text.as_str())
                .eq([yog_script_ids::system::PROVIDE]) =>
        {
            attr
        }
        _ => return Err("only [Provide] is supported on a native numeric function".into()),
    };
    match attr.args.as_slice() {
        [arg] if arg.name.is_none() && arg.pass.is_none() => match &arg.value.kind {
            ExprKind::Str(segments) => match segments.as_slice() {
                [StrSeg::Text(address)] => Ok(Some(address.clone())),
                _ => Err("native [Provide] needs a literal address".into()),
            },
            _ => Err("native [Provide] needs a literal address".into()),
        },
        _ => Err("native [Provide] needs one address".into()),
    }
}

fn numeric_type(ty: &Type) -> Result<&'static str> {
    match ty {
        Type::I32 => Ok("i32"),
        Type::I64 => Ok("i64"),
        Type::F64 => Ok("f64"),
        Type::Bool => Ok("bool"),
        _ => Err(format!("unsupported native scalar type: {ty}")),
    }
}
