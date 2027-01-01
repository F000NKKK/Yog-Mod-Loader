//! Project-aware native checking and emission. Resolve authored types using
//! the normal Yog Script analyzer, before the Rust lowering pass sees them.
//! The caller decides which authored files are native; no fallback to Java.

use std::collections::{BTreeMap, BTreeSet};

use yog_codegen_ys::interop::ImportMetadata;
use yog_data::Diagnostic;
use yog_script_analyze::{
    Checked, Env,
    ast::{Decl, DeclKind, Modifier, Pass, TypeKind},
};

use super::{
    FlatSymbolKind, NativeImportPlan, PublicClassMembers, PublicConstants, RustSource,
    native_error, record::Records, source,
};

/// One authored source file in a native compilation unit.
#[derive(Clone, Copy)]
pub struct NativeSource<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

/// Check all selected native sources together and emit one Rust compilation
/// unit. In particular a class can resolve types declared in other .ys files;
/// unsupported lowering is reported with the original file and no partial
/// Rust source is returned.
pub fn lower_project(files: &[NativeSource<'_>]) -> Result<RustSource, Vec<Diagnostic>> {
    lower_project_inner(files, None, &[], &super::LocalBindings::default())
}

/// Explicitly use the runtime-backed task ABI for a host that needs it.
/// Ordinary lowering selects it automatically when checked work requires it.
pub fn lower_project_with_runtime(
    files: &[NativeSource<'_>],
) -> Result<RustSource, Vec<Diagnostic>> {
    lower_project_inner(files, Some(true), &[], &super::LocalBindings::default())
}

/// Select an exact compiled Rust import contract. Generated declaration
/// files are checked together with authored sources, not hand-authored again.
pub struct NativeImportSpec<'a> {
    pub metadata: &'a ImportMetadata,
    pub address: &'a str,
    pub class_name: &'a str,
    pub optional_transport: bool,
}

pub fn lower_project_with_imports(
    files: &[NativeSource<'_>],
    imports: &[NativeImportSpec<'_>],
) -> Result<RustSource, Vec<Diagnostic>> {
    let plans = imports
        .iter()
        .map(|spec| {
            NativeImportPlan::from_metadata(
                spec.metadata,
                spec.address,
                spec.class_name,
                spec.optional_transport,
            )
            .map_err(|detail| native_error("<imports>", detail))
        })
        .collect::<Result<Vec<_>, _>>()?;
    lower_project_inner(files, None, &plans, &super::LocalBindings::default())
}

/// One class per dependency, with all selected methods in deterministic order.
/// Identical shared records are emitted once; conflicting records, class
/// owners or methods are rejected rather than overwritten.
#[cfg(test)]
pub(super) fn import_declarations(
    plans: &[NativeImportPlan],
) -> Result<BTreeMap<String, String>, String> {
    import_declarations_with_objects(plans, std::iter::empty())
}

pub(super) fn import_declarations_with_objects<'a>(
    plans: impl IntoIterator<Item = &'a NativeImportPlan>,
    factories: impl IntoIterator<
        Item = (
            &'a yog_codegen_ys::interop::RequestBinding,
            &'a yog_codegen_ys::object_import::ObjectImports,
        ),
    >,
) -> Result<BTreeMap<String, String>, String> {
    use yog_codegen_ys::interop::ResultBinding;
    let mut generated = BTreeMap::new();
    let mut record_contracts = BTreeMap::new();
    let mut enum_contracts = BTreeMap::new();
    let mut classes: BTreeMap<&str, (&str, BTreeMap<&str, String>)> = BTreeMap::new();
    let value_methods = plans.into_iter().map(|plan| {
        let binding = &plan.generated.binding;
        Ok::<_, String>((
            binding.address.as_str(),
            binding.class_name.as_str(),
            binding.method_name.as_str(),
            binding.method_source(),
            binding.enums.as_slice(),
            binding.records.as_slice(),
        ))
    });
    let object_methods = factories.into_iter().map(|(binding, objects)| {
        Ok::<_, String>((
            binding.address.as_str(),
            binding.class_name.as_str(),
            binding.method_name.as_str(),
            binding.object_method_source(objects)?,
            binding.enums.as_slice(),
            binding.records.as_slice(),
        ))
    });
    for method in value_methods.chain(object_methods) {
        let (address, class, name, source, enums, records) = method?;
        let (provider, _) = yog_ids::split(address);
        let (owner, methods) = classes
            .entry(class)
            .or_insert_with(|| (provider, BTreeMap::new()));
        if *owner != provider {
            return Err("conflicting verified import class providers".into());
        }
        if methods.insert(name, source).is_some() {
            return Err("duplicate verified import method".into());
        }
        for enumeration in enums {
            if let Some(previous) = enum_contracts.insert(enumeration.name.as_str(), enumeration)
                && previous != enumeration
            {
                return Err("conflicting verified import enum contracts".into());
            }
        }
        for record in records {
            if let Some(previous) = record_contracts.insert(record.name.as_str(), record)
                && previous != record
            {
                return Err("conflicting verified import record contracts".into());
            }
        }
    }
    for (name, enumeration) in enum_contracts {
        if record_contracts.contains_key(name) {
            return Err("verified enum collides with record".into());
        }
        generated.insert(format!("{name}.ys"), enumeration.source());
    }
    for (name, record) in record_contracts {
        generated.insert(format!("{name}.ys"), record.source());
    }
    for (name, (_, methods)) in classes {
        if generated
            .insert(
                format!("{name}.ys"),
                ResultBinding::class_methods_source(name, methods.into_values()),
            )
            .is_some()
        {
            return Err("verified import class collides with dependency type".into());
        }
    }
    Ok(generated)
}

/// Prepare the declarations once for all project consumers. Local native
/// declarations must never overwrite a dependency's generated contract.
pub(super) fn project_declarations(
    plans: &[NativeImportPlan],
    local: &super::LocalBindings,
) -> Result<BTreeMap<String, String>, String> {
    project_declarations_with_objects(plans, local, std::iter::empty())
}

pub(super) fn project_declarations_with_objects<'a>(
    plans: &'a [NativeImportPlan],
    local: &super::LocalBindings,
    factories: impl IntoIterator<
        Item = (
            &'a yog_codegen_ys::interop::RequestBinding,
            &'a yog_codegen_ys::object_import::ObjectImports,
        ),
    >,
) -> Result<BTreeMap<String, String>, String> {
    let mut generated = import_declarations_with_objects(plans, factories)?;
    for (name, source) in local.declarations() {
        if generated.insert(name, source).is_some() {
            return Err("local native exports collide with a dependency import".into());
        }
    }
    Ok(generated)
}

pub(super) fn lower_project_inner(
    files: &[NativeSource<'_>],
    force_runtime: Option<bool>,
    plans: &[NativeImportPlan],
    local: &super::LocalBindings,
) -> Result<RustSource, Vec<Diagnostic>> {
    let generated =
        project_declarations(plans, local).map_err(|detail| native_error("<imports>", detail))?;
    lower_project_snapshot(files, force_runtime, plans, local, &generated)
}

/// Consume the exact declaration snapshot already prepared for the editor
/// and artifact publication, rather than regenerating a second view.
pub(super) fn lower_project_snapshot(
    files: &[NativeSource<'_>],
    force_runtime: Option<bool>,
    plans: &[NativeImportPlan],
    local: &super::LocalBindings,
    generated: &BTreeMap<String, String>,
) -> Result<RustSource, Vec<Diagnostic>> {
    let snapshot = check_snapshot(files, generated)?;
    lower_checked_snapshot(
        &snapshot.checked,
        force_runtime,
        plans,
        generated,
        local,
        ObjectLowering::default(),
    )
}

pub(super) fn lower_object_project(
    files: &[NativeSource<'_>],
    owners: &BTreeMap<String, String>,
) -> Result<RustSource, Vec<Diagnostic>> {
    let generated = BTreeMap::new();
    let snapshot = check_snapshot(files, &generated)?;
    lower_checked_snapshot(
        &snapshot.checked,
        None,
        &[],
        &generated,
        &super::LocalBindings::default(),
        ObjectLowering {
            interfaces: Some(owners),
            ..Default::default()
        },
    )
}

pub(super) struct CheckedSnapshot<'a> {
    pub checked: Vec<(NativeSource<'a>, Checked)>,
    pub declarations: Vec<Vec<Decl>>,
}

pub(super) fn check_snapshot<'a>(
    files: &[NativeSource<'a>],
    generated: &'a BTreeMap<String, String>,
) -> Result<CheckedSnapshot<'a>, Vec<Diagnostic>> {
    if files.is_empty() {
        return Err(native_error(
            "<project>",
            "native compilation requires authored sources",
        ));
    }
    let mut files = files.to_vec();
    if files.iter().any(|file| generated.contains_key(file.name)) {
        return Err(native_error(
            "<imports>",
            "verified import file collides with authored source",
        ));
    }
    files.extend(generated.iter().map(|(name, text)| NativeSource {
        name: name.as_str(),
        text: text.as_str(),
    }));
    files.sort_unstable_by_key(|file| file.name);
    let mut names = BTreeSet::new();
    let mut problems = Vec::new();
    for file in &files {
        if !names.insert(file.name) {
            problems.extend(native_error(file.name, "duplicate native source filename"));
        }
        if yog_script_analyze::is_nanites(file.name) {
            problems.extend(native_error(file.name, "Yog Nanite Script is JVM-only"));
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let declared: Vec<_> = files
        .iter()
        .map(|file| yog_script_analyze::declarations(file.name, file.text, Env::default()))
        .collect();
    let mut checked = Vec::with_capacity(files.len());
    for (index, file) in files.iter().enumerate() {
        let others: Vec<_> = declared
            .iter()
            .enumerate()
            .filter_map(|(other, decls)| (other != index).then_some(decls.as_slice()))
            .collect();
        let unit = yog_script_analyze::check_in(
            file.name,
            file.text,
            Env {
                others: &others,
                ..Env::default()
            },
        );
        if unit.problems.iter().any(Diagnostic::is_error) {
            problems.extend(unit.problems);
        } else {
            checked.push((*file, unit));
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(CheckedSnapshot {
        checked,
        declarations: declared,
    })
}

#[derive(Clone, Copy, Default)]
pub(super) struct ObjectLowering<'a> {
    pub proxies: Option<&'a super::NativeObjectProxies>,
    pub interfaces: Option<&'a BTreeMap<String, String>>,
    pub promoted: Option<&'a super::object_bindings::local::LocalOwners>,
    /// Dependency declarations selected for native trait emission are part
    /// of the generated prelude, not independently authored source files.
    pub generated_interfaces: Option<&'a std::collections::BTreeSet<String>>,
}

pub(super) fn lower_checked_snapshot(
    checked: &[(NativeSource<'_>, Checked)],
    force_runtime: Option<bool>,
    plans: &[NativeImportPlan],
    generated: &BTreeMap<String, String>,
    local: &super::LocalBindings,
    objects: ObjectLowering<'_>,
) -> Result<RustSource, Vec<Diagnostic>> {
    match force_runtime {
        Some(runtime) => lower_checked(checked, runtime, plans, generated, local, objects),
        None => match lower_checked(checked, false, plans, generated, local, objects) {
            Ok(ready) => Ok(ready),
            Err(_) => lower_checked(checked, true, plans, generated, local, objects),
        },
    }
}

/// Native type/owner names must remain unique. Flat member names can repeat
/// across distinct checked owners and are disambiguated before emission.
fn global_names(checked: &Checked) -> Vec<(u8, &str)> {
    let mut names = Vec::new();
    for decl in &checked.file.decls {
        match &decl.kind {
            DeclKind::Mod { name, .. } => names.push((3, name.text.as_str())),
            DeclKind::Type { name, .. } | DeclKind::Enum { name, .. } => {
                names.push((2, name.text.as_str()));
            }
            _ => {}
        }
    }
    names
}

fn flat_symbol_conflicts<'a>(
    checked: &'a [(NativeSource<'_>, Checked)],
    generated: &BTreeMap<String, String>,
) -> BTreeSet<(FlatSymbolKind, &'a str)> {
    let mut owners = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for (file, unit) in checked {
        // Imported declaration-only files emit no flat Rust member symbols.
        if generated.contains_key(file.name) {
            continue;
        }
        for decl in &unit.file.decls {
            let DeclKind::Mod { name, body } = &decl.kind else {
                continue;
            };
            if super::stateful_mod(body) {
                continue;
            }
            for member in body {
                let key = match &member.kind {
                    DeclKind::Method(method) => (FlatSymbolKind::Method, method.name.text.as_str()),
                    DeclKind::Field(field) => (FlatSymbolKind::Constant, field.name.text.as_str()),
                    _ => continue,
                };
                if owners
                    .insert(key, name.text.as_str())
                    .is_some_and(|previous| previous != name.text)
                {
                    conflicts.insert(key);
                }
            }
        }
    }
    conflicts
}

fn lower_checked(
    checked: &[(NativeSource<'_>, Checked)],
    pending_tasks: bool,
    plans: &[NativeImportPlan],
    generated: &BTreeMap<String, String>,
    local: &super::LocalBindings,
    objects: ObjectLowering<'_>,
) -> Result<RustSource, Vec<Diagnostic>> {
    let mut code = String::new();
    let mut generated_traits = String::new();
    let mut tasks = super::ready_task::Requirements::default();
    let mut providers = BTreeMap::new();
    let mut subscriptions = Vec::new();
    let mut fragments = BTreeMap::new();
    let mut names = BTreeMap::new();
    let mut problems = Vec::new();
    // Verified declarations are analyzer-only. Their native values belong
    // to the adapter; ordinary value-record lowering must not create aliases
    // to types whose standalone source emission is deliberately skipped.
    let records = Records::collect(
        checked
            .iter()
            .filter(|(file, _)| !generated.contains_key(file.name))
            .map(|(_, unit)| unit),
    );
    let mut public_constants = PublicConstants::new();
    for (class, field) in checked
        .iter()
        .filter(|(file, _)| !generated.contains_key(file.name))
        .flat_map(|(_, unit)| class_constants(unit))
    {
        public_constants.entry(class).or_default().insert(field);
    }
    let mut classes = PublicClassMembers {
        pending_tasks,
        flat_symbol_conflicts: flat_symbol_conflicts(checked, generated),
        verified_imports: plans,
        carriers: plans
            .iter()
            .map(|plan| super::import_plan::Carriers::value(&plan.generated.binding))
            .chain(
                objects
                    .proxies
                    .into_iter()
                    .flat_map(|objects| objects.factory_carriers()),
            )
            .collect(),
        object_proxies: objects.proxies,
        owner_interfaces: objects.interfaces,
        local_owners: objects.promoted,
        local_bindings: local.owners(),
        ..Default::default()
    };
    // A generated declaration only supplies compile-time literals. Runtime
    // methods and properties still require their own checked native contract.
    for (file, unit) in checked {
        if generated.contains_key(file.name) {
            for decl in &unit.file.decls {
                collect_declaration_constants(
                    decl,
                    unit,
                    &mut Vec::new(),
                    &mut classes.declaration_constants,
                );
            }
        }
    }
    // Collect authored interface declarations before module signatures: a
    // consumer must never depend on the input file's enumeration order.
    for (file, unit) in checked {
        if generated.contains_key(file.name) {
            continue;
        }
        if let Some(decl) = super::single_native_type(unit)
            && let DeclKind::Type { word, name, .. } = &decl.kind
            && word.text == "interface"
        {
            classes.interfaces.insert(&name.text, (unit, decl));
        }
    }
    for (file, unit) in checked {
        classes.collect(unit, &records, !generated.contains_key(file.name));
    }
    if let Err(detail) = classes.validate_owned_layouts() {
        return Err(native_error("<project>", detail));
    }
    for (file, unit) in checked {
        // Source-only imported interfaces never define a native symbol.
        // Preserve the existing collision check for all emitted Rust types
        // and generated value adapters.
        let declaration_only_interface = generated.contains_key(file.name)
            && unit.file.decls.iter().any(|d| {
                matches!(&d.kind,
                DeclKind::Type { word, .. } if word.text == "interface")
            });
        if declaration_only_interface {
            continue;
        }
        for name in global_names(unit) {
            if let Some(previous) = names.insert(name, file.name)
                && previous != file.name
            {
                problems.extend(native_error(
                    file.name,
                    format!("native symbol {:?} also emitted by {previous}", name.1),
                ));
            }
        }
        if generated.contains_key(file.name) {
            continue;
        }
        match source(unit, &records, &public_constants, &classes) {
            Ok(output) => {
                tasks.merge(output.tasks);
                subscriptions.extend(output.subscriptions);
                if objects
                    .generated_interfaces
                    .is_some_and(|files| files.contains(file.name))
                {
                    generated_traits.push_str(&output.code);
                    generated_traits.push('\n');
                } else {
                    let start = code.len();
                    code.push_str(&output.code);
                    fragments.insert(file.name.to_owned(), start..code.len());
                    code.push('\n');
                }
                for (address, provider) in output.providers {
                    if providers.insert(address.clone(), provider).is_some() {
                        problems.extend(native_error(
                            file.name,
                            format!("duplicate native export address {address:?}"),
                        ));
                    }
                }
            }
            Err(detail) => problems.extend(native_error(file.name, detail)),
        }
    }
    if problems.is_empty() {
        // The entire dependency surface is available to the analyzer, but
        // only calls actually selected by native lowering produce wire
        // adapters. Keep them in the shared prelude used by both flat and
        // split compilation units, shifting authored fragment offsets.
        let mut prelude = local.native_source();
        prelude.push_str(&generated_traits);
        prelude.push_str(
            &super::import_plan::project_adapters(
                plans,
                &classes.used_verified_imports.borrow(),
                &classes.used_verified_records.borrow(),
                &classes.carriers,
                &classes.used_object_factories.borrow(),
            )
            .map_err(|detail| native_error("<imports>", detail))?,
        );
        if let Some(proxies) = objects.proxies {
            let used = classes.used_object_factories.borrow();
            if !used.is_empty()
                || objects
                    .promoted
                    .is_some_and(|plan| !plan.bindings.is_empty())
            {
                prelude.push_str(&proxies.code);
                for (index, _, _, _, factory) in proxies.checked_factories() {
                    if used.contains(&index) {
                        let source = factory
                            .project_source(&proxies.views)
                            .map_err(|detail| native_error("<imports>", detail))?;
                        prelude.push_str(&format!(
                            "mod yog_object_factory_{index} {{\n{source}\n}}\n"
                        ));
                    }
                }
            }
        }
        for range in fragments.values_mut() {
            range.start += prelude.len();
            range.end += prelude.len();
        }
        code.insert_str(0, &prelude);
        let mut output = RustSource::new(code, providers);
        output.fragments = fragments;
        output.subscriptions = subscriptions;
        output.runtime_plan = tasks.runtime || classes.async_di.get();
        output.tasks = tasks;
        output.requires_di = classes.uses_di.get();
        output.script_entrypoint = checked.iter().any(|(file, unit)| {
            file.name == yog_ids::project::SCRIPT_ROOT && super::entrypoint::checked(unit)
        });
        output.registers_object_owners = objects.proxies.is_some()
            && objects
                .promoted
                .is_some_and(|plan| !plan.bindings.is_empty());
        output.requires_sdk = classes.uses_sdk.get()
            || !classes.used_verified_imports.borrow().is_empty()
            || !classes.used_object_factories.borrow().is_empty()
            || !local.is_empty();
        Ok(output.finish())
    } else {
        Err(problems)
    }
}

/// Collect literal public constants under their complete static owner path.
/// Do not emit an entire generated class just to read a numeric or text value.
fn collect_declaration_constants(
    decl: &Decl,
    checked: &Checked,
    path: &mut Vec<String>,
    constants: &mut BTreeMap<Vec<String>, (yog_script_analyze::Type, String)>,
) {
    let DeclKind::Type {
        word,
        name,
        header,
        body,
        ..
    } = &decl.kind
    else {
        return;
    };
    if word.text != "class"
        || !decl.has(Modifier::Public)
        || !decl.has(Modifier::Static)
        || !header.generics.is_empty()
    {
        return;
    }
    path.push(name.text.clone());
    for member in body {
        if let DeclKind::Field(field) = &member.kind
            && member.has(Modifier::Public)
            && member.has(Modifier::Const)
            && let Some(literal) = super::emit::declaration_literal(field, &checked.types)
        {
            path.push(field.name.text.clone());
            constants.insert(path.clone(), literal);
            path.pop();
        } else {
            collect_declaration_constants(member, checked, path, constants);
        }
    }
    path.pop();
}

/// Only constants from native types in the checked unit can be referenced.
fn class_constants(checked: &Checked) -> Vec<(&str, &str)> {
    let Some(decl) = super::single_native_type(checked) else {
        return Vec::new();
    };
    let DeclKind::Type {
        word, name, body, ..
    } = &decl.kind
    else {
        return Vec::new();
    };
    if !matches!(word.text.as_str(), "class" | "struct") {
        return Vec::new();
    }
    body.iter()
        .filter_map(|member| {
            if !member.has(Modifier::Public) || !member.has(Modifier::Const) {
                return None;
            }
            let DeclKind::Field(field) = &member.kind else {
                return None;
            };
            Some((name.text.as_str(), field.name.text.as_str()))
        })
        .collect()
}

impl<'a> PublicClassMembers<'a> {
    fn collect_value_loans(&mut self, owner: &'a str, method: &'a yog_script_analyze::ast::Method) {
        let borrows: BTreeMap<_, _> = method
            .params
            .iter()
            .enumerate()
            .filter_map(|(index, param)| match param.pass {
                Some(mode @ (Pass::In | Pass::Ref)) => Some((index, mode)),
                _ => None,
            })
            .collect();
        if !borrows.is_empty() {
            self.value_borrows
                .insert((owner, method.name.text.as_str()), borrows);
        }
    }

    /// Public members of authored classes; aliases must never cross out of
    /// the selected native partition.
    fn collect(&mut self, checked: &'a Checked, records: &Records<'a>, authored: bool) {
        for decl in &checked.file.decls {
            if let DeclKind::Mod { name, body } = &decl.kind
                && !super::stateful_mod(body)
                && decl.modifiers.is_empty()
                && decl.attributes.is_empty()
            {
                let public = body
                    .iter()
                    .filter(|member| member.has(Modifier::Public))
                    .filter_map(|decl| {
                        super::stateless_callable(decl, &checked.types, records, self)
                    })
                    .map(|method| method.name.text.as_str())
                    .collect();
                self.stateless_mod_methods
                    .insert(name.text.as_str(), public);
                for decl in body {
                    if let Some(method) =
                        super::stateless_callable(decl, &checked.types, records, self)
                    {
                        self.collect_value_loans(name.text.as_str(), method);
                    }
                }
            }
        }
        let Some(decl) = super::single_native_type(checked) else {
            return;
        };
        let DeclKind::Type {
            word, name, body, ..
        } = &decl.kind
        else {
            return;
        };
        if word.text == "interface" {
            if authored {
                self.interfaces.insert(&name.text, (checked, decl));
            }
            return;
        }
        if word.text == "struct" {
            for member in body {
                if let DeclKind::Method(method) = &member.kind {
                    self.collect_value_loans(name.text.as_str(), method);
                }
            }
            return;
        }
        if word.text != "class" {
            return;
        }
        let class = name.text.as_str();
        if decl.has(Modifier::Sealed) {
            self.sealed.insert(class);
            let fields = body
                .iter()
                .filter_map(|member| {
                    let DeclKind::Field(field) = &member.kind else {
                        return None;
                    };
                    let TypeKind::Path { path, args } = &field.ty.kind else {
                        return None;
                    };
                    let [target] = path.as_slice() else {
                        return None;
                    };
                    (!member.has(Modifier::Const) && args.is_empty())
                        .then_some(target.text.as_str())
                })
                .collect();
            self.owned_fields.insert(class, fields);
            let constructors: Vec<_> = body
                .iter()
                .filter_map(|member| {
                    let DeclKind::Ctor(ctor) = &member.kind else {
                        return None;
                    };
                    Some((member, ctor))
                })
                .collect();
            let public = if constructors.is_empty() {
                vec![Some(&[][..])]
            } else {
                constructors
                    .into_iter()
                    .map(|(member, ctor)| {
                        member
                            .has(Modifier::Public)
                            .then_some(ctor.params.as_slice())
                    })
                    .collect()
            };
            self.constructors.insert(class, public);
            self.class_types.insert(class, &checked.types);
        }
        for member in body {
            if let DeclKind::Method(method) = &member.kind {
                let borrows: BTreeMap<_, _> = method
                    .params
                    .iter()
                    .enumerate()
                    .filter_map(|(index, param)| {
                        (param.pass == Some(Pass::In)
                            && (super::verified_import::readonly_parameter(param, &self.carriers)
                                .is_some()
                                || super::readonly_value_parameter(param, &checked.types, records)
                                    .is_some()))
                        .then_some((index, Pass::In))
                    })
                    .collect();
                if !borrows.is_empty() {
                    self.value_borrows
                        .insert((class, method.name.text.as_str()), borrows);
                }
            }
            if let DeclKind::Method(method) = &member.kind
                && super::rust_import::declared(member)
            {
                self.rust_imports
                    .entry(class)
                    .or_default()
                    .insert(&method.name.text);
            }
            if !member.has(Modifier::Public) {
                continue;
            }
            match &member.kind {
                DeclKind::Method(method) if member.has(Modifier::Static) => {
                    self.static_methods
                        .entry(class)
                        .or_default()
                        .insert(&method.name.text);
                    if member.has(Modifier::Async) {
                        self.async_static_methods
                            .entry(class)
                            .or_default()
                            .insert(&method.name.text);
                    }
                }
                DeclKind::Method(method) if member.has(Modifier::Readonly) => {
                    self.readonly_methods
                        .entry(class)
                        .or_default()
                        .insert(&method.name.text);
                }
                DeclKind::Method(method) => {
                    self.mutating_methods
                        .entry(class)
                        .or_default()
                        .insert(&method.name.text);
                }
                DeclKind::Property { name, .. } if !member.has(Modifier::Static) => {
                    self.properties.entry(class).or_default().insert(&name.text);
                }
                DeclKind::Indexer(_) if decl.has(Modifier::Sealed) => {
                    self.public_indexers.insert(class);
                }
                _ => {}
            }
        }
    }
    /// Direct owned fields have an inline Rust layout. Remove leaves until
    /// either every sealed class is laid out or a recursive component remains.
    fn validate_owned_layouts(&self) -> Result<(), String> {
        let mut pending = self.owned_fields.clone();
        while !pending.is_empty() {
            let leaves: Vec<_> = pending
                .iter()
                .filter(|(_, fields)| fields.iter().all(|target| !pending.contains_key(target)))
                .map(|(&class, _)| class)
                .collect();
            if leaves.is_empty() {
                return Err(format!(
                    "recursive native owned class layout: {}",
                    pending.keys().copied().collect::<Vec<_>>().join(", ")
                ));
            }
            for class in leaves {
                pending.remove(class);
            }
        }
        Ok(())
    }
}
