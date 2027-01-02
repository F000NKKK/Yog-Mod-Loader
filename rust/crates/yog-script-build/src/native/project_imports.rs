//! Shared project-level Rust import discovery for the build and editor.
mod object_declarations;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use yog_codegen_ys::{
    interop::{GeneratedImport, ImportMetadata, RequestBinding, decode_import_metadata},
    object_import::ObjectImports,
};
use yog_data::{Diagnostic, Schema};
use yog_formats::manifest::{ManifestFile, ScriptImport};

use super::{
    NativeImportPlan, NativeSource, RustSource,
    project::{
        ObjectLowering, check_snapshot, lower_checked_snapshot, project_declarations,
        project_declarations_with_objects,
    },
};

/// A dependency resolved by Cargo, with compiled metadata from that exact
/// package. The editor consumes this same generated snapshot, never scans
/// arbitrary registry directories or launches Cargo on each edit.
#[derive(Clone, Schema)]
pub struct DependencyImportSnapshot {
    pub mod_id: String,
    pub package_id: String,
    pub api_package_id: Option<String>,
    pub features: Vec<String>,
    pub api_features: Vec<String>,
    pub metadata: ImportMetadata,
}

#[derive(Schema)]
struct DependencyImportCache {
    manifest: String,
    lock: String,
    entries: Vec<DependencyImportSnapshot>,
}

fn cargo_lock(root: &Path) -> PathBuf {
    root.join(yog_ids::project::OBJ).join("Cargo.lock")
}

fn cache_path(root: &Path) -> Result<PathBuf, String> {
    let relative = Path::new(yog_ids::project::SCRIPT_IMPORT_CACHE);
    let mut path = root.to_path_buf();
    for component in relative
        .parent()
        .ok_or("missing import cache directory")?
        .components()
    {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(format!("not a generated directory: {}", path.display())),
        }
    }
    let path = root.join(relative);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        _ => Err(format!("not a generated file: {}", path.display())),
    }
}

impl DependencyImportSnapshot {
    pub fn write_cache(root: &Path, entries: Vec<Self>) -> Result<(), String> {
        let path = cache_path(root)?;
        let manifest = fs::read_to_string(root.join(yog_ids::file::MANIFEST))
            .map_err(|error| error.to_string())?;
        let lock = fs::read_to_string(cargo_lock(root)).map_err(|error| error.to_string())?;
        let bytes = yog_data::to_bytes(&DependencyImportCache {
            manifest,
            lock,
            entries,
        });
        if fs::read(&path).is_ok_and(|existing| existing == bytes) {
            return Ok(());
        }
        fs::create_dir_all(path.parent().ok_or("missing import cache directory")?)
            .map_err(|error| error.to_string())?;
        // The editor can read while generation is running; publish only a
        // complete cache. create_new prevents following a stale temp symlink.
        use std::io::Write as _;
        let temporary = path.with_extension(format!(
            "tmp-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        let result = file.write_all(&bytes).and_then(|_| {
            drop(file);
            fs::rename(&temporary, &path)
        });
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result.map_err(|error| error.to_string())
    }

    fn read_cache(root: &Path, manifest: &str) -> Result<Vec<Self>, String> {
        let path = cache_path(root)?;
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let cache: DependencyImportCache = yog_data::read_bytes(&bytes)
            .map_err(|error| format!("invalid generated import cache: {error:?}"))?;
        let lock = match fs::read_to_string(cargo_lock(root)) {
            Ok(lock) => lock,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        if cache.manifest != manifest || cache.lock != lock {
            return Ok(Vec::new());
        }
        Ok(cache.entries)
    }
}

/// The resolved request side of a live export, independently checked against
/// the actual compiled Schema. Unsupported shapes stay explicit.
pub(super) type ObjectRequests = BTreeMap<String, Result<RequestBinding, String>>;

/// One backend-specific view of the shared verified dependency snapshot.
/// Source and record metadata must be consumed together.
pub struct JvmImports {
    pub sources: Vec<(String, String)>,
    pub records: Vec<yog_codegen_ys::interop::RecordBinding>,
    pub enums: Vec<yog_codegen_ys::interop::EnumBinding>,
}

/// A verified immutable snapshot of the native import selections.
#[derive(Default)]
pub struct ProjectImports {
    plans: Vec<NativeImportPlan>,
    objects: BTreeMap<String, ObjectImports>,
    object_requests: BTreeMap<String, ObjectRequests>,
    local: super::LocalBindings,
    declarations: BTreeMap<String, String>,
    unsupported: BTreeMap<String, String>,
}

impl ProjectImports {
    pub fn read(root: &Path, settings: &[ScriptImport]) -> Result<Self, String> {
        let mut plans = Vec::new();
        let local = super::LocalBindings::read(root)?;
        if settings.is_empty() {
            let declarations = local.declarations();
            return Ok(Self {
                local,
                declarations,
                ..Self::default()
            });
        }
        let root = root.canonicalize().map_err(|error| error.to_string())?;
        for entry in settings {
            let path = metadata_path(&root, &entry.metadata)?;
            let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            let metadata = decode_import_metadata(&bytes)
                .map_err(|error| format!("{}: {error}", entry.metadata))?;
            plans.push(
                NativeImportPlan::from_metadata(
                    &metadata,
                    &entry.address,
                    &entry.class_name,
                    !entry.required,
                )
                .map_err(|error| format!("script.imports: {}: {error}", entry.address))?,
            );
        }
        let declarations = project_declarations(&plans, &local)?;
        Ok(Self {
            plans,
            local,
            declarations,
            ..Self::default()
        })
    }

    /// Add a resolved dependency's compiled export metadata. Expose every
    /// currently representable contract under its deterministic provider
    /// class. Retain the reason for every unsupported contract so callers
    /// can distinguish incomplete language support from a missing provider.
    pub fn add_dependency(
        &mut self,
        mod_id: &str,
        metadata: &ImportMetadata,
    ) -> Result<(), String> {
        let class = GeneratedImport::dependency_class(mod_id)?;
        let objects = ObjectImports::from_metadata(mod_id, metadata)?;
        if self
            .objects
            .get(mod_id)
            .is_some_and(|prior| prior != &objects)
        {
            return Err(format!("resolved object contract for {mod_id} changed"));
        }
        let object_requests: ObjectRequests = objects
            .results()
            .map(|result| {
                (
                    result.address.clone(),
                    RequestBinding::from_metadata(metadata, &result.address, &class),
                )
            })
            .collect();
        if self
            .object_requests
            .get(mod_id)
            .is_some_and(|prior| prior != &object_requests)
        {
            return Err(format!(
                "resolved object request contract for {mod_id} changed"
            ));
        }
        let mut addresses = std::collections::BTreeSet::new();
        let mut next = Vec::new();
        let mut unsupported = BTreeMap::new();
        for contract in &metadata.contracts {
            let address = &contract.descriptor.address;
            let (owner, _) = yog_ids::split(address);
            if owner != mod_id || !addresses.insert(address.as_str()) {
                return Err(format!(
                    "invalid or duplicate export contract for {mod_id}: {address}"
                ));
            }
            // An older explicitly selected import still works. Do not
            // generate an additional public alias for that same address.
            if let Some(selected) = self
                .plans
                .iter()
                .find(|plan| plan.generated.binding.address == *address)
            {
                let prior = &selected.generated.binding;
                let resolved = NativeImportPlan::from_metadata(
                    metadata,
                    address,
                    &prior.class_name,
                    prior.optional_transport,
                )
                .map_err(|reason| {
                    format!("resolved export {address} differs from explicit selection: {reason}")
                })?;
                if resolved.generated != selected.generated || resolved.rust != selected.rust {
                    return Err(format!(
                        "resolved export {address} differs from explicit selection"
                    ));
                }
                continue;
            }
            if objects.result(address).is_some() {
                let reason = match &object_requests[address] {
                    Err(reason) => Some(reason.clone()),
                    Ok(_) => None,
                };
                if let Some(reason) = reason {
                    unsupported.insert(address.clone(), reason);
                }
                continue;
            }
            match NativeImportPlan::from_metadata(metadata, address, &class, true) {
                Ok(plan) => next.push(plan),
                Err(reason) => {
                    unsupported.insert(address.clone(), reason);
                }
            }
        }
        next.sort_by(|left, right| {
            left.generated
                .binding
                .address
                .cmp(&right.generated.binding.address)
        });
        let old_len = self.plans.len();
        self.plans.extend(next);
        let factories = self
            .objects
            .iter()
            .filter(|(provider, _)| provider.as_str() != mod_id)
            .map(|(provider, objects)| (objects, &self.object_requests[provider]))
            .chain(std::iter::once((&objects, &object_requests)))
            .flat_map(|(objects, requests)| {
                requests
                    .values()
                    .filter_map(|request| request.as_ref().ok())
                    .map(move |request| (request, objects))
            });
        match project_declarations_with_objects(&self.plans, &self.local, factories).and_then(
            |mut generated| {
                object_declarations::extend(
                    &mut generated,
                    self.objects
                        .iter()
                        .filter(|(provider, _)| provider.as_str() != mod_id)
                        .map(|(_, objects)| objects)
                        .chain(std::iter::once(&objects)),
                )?;
                Ok(generated)
            },
        ) {
            Ok(declarations) => {
                self.declarations = declarations;
                self.unsupported.extend(unsupported);
                self.objects.insert(mod_id.to_owned(), objects);
                self.object_requests
                    .insert(mod_id.to_owned(), object_requests);
                Ok(())
            }
            Err(error) => {
                self.plans.truncate(old_len);
                Err(error)
            }
        }
    }

    /// Exact live-object contract index from the same compiled dependency
    /// snapshot used by value imports and editor discovery. Declarations
    /// carry no live proxy or dispatch implementation on their own.
    pub fn object_imports(&self, provider: &str) -> Option<&ObjectImports> {
        self.objects.get(provider)
    }

    /// Compile native consumers with proxy implementations from the same
    /// verified dependency snapshot as CLI/editor declaration discovery.
    /// The toolchain selects the dependency, never the individual signatures.
    #[doc(hidden)]
    pub fn lower_object_consumer(
        &self,
        provider: &str,
        files: &[NativeSource<'_>],
    ) -> Result<super::NativeObjectConsumer, Vec<Diagnostic>> {
        self.lower_object_consumers(&[provider], files)
    }

    /// Build a single typed facade for each closed interface across all
    /// selected dependencies. Provider identity remains with the owner,
    /// never in the language's nominal interface type.
    #[doc(hidden)]
    pub fn lower_object_consumers(
        &self,
        providers: &[&str],
        files: &[NativeSource<'_>],
    ) -> Result<super::NativeObjectConsumer, Vec<Diagnostic>> {
        let snapshot = check_snapshot(files, &self.declarations)?;
        object_declarations::verify(&snapshot, &self.declarations, self.objects.values())
            .map_err(|detail| super::native_error("<object-proxies>", detail))?;
        let selection = providers.iter().map(|provider| (*provider, None)).collect();
        self.lower_selected_objects(&snapshot, &selection, false, &self.declarations)
    }

    /// An absent address set is reserved for explicit consumers which
    /// request every view of a provider. Ordinary code uses exact checked
    /// factory addresses, never all exports of a dependency.
    fn lower_selected_objects(
        &self,
        snapshot: &super::project::CheckedSnapshot<'_>,
        providers: &BTreeMap<&str, Option<BTreeSet<&str>>>,
        ordinary: bool,
        declarations: &BTreeMap<String, String>,
    ) -> Result<super::NativeObjectConsumer, Vec<Diagnostic>> {
        let plan = || -> Result<_, String> {
            if providers.is_empty() {
                return Err("native object consumer requires providers".into());
            }
            let all: Vec<_> = snapshot.declarations.iter().map(Vec::as_slice).collect();
            let mut plans = BTreeMap::new();
            let mut allowed = BTreeMap::<_, std::collections::BTreeSet<_>>::new();
            let mut lineage = BTreeMap::new();
            let mut selected = std::collections::BTreeSet::new();
            for (provider, addresses) in providers {
                let objects = self
                    .objects
                    .get(*provider)
                    .ok_or("missing object provider")?;
                if objects.views().next().is_none() {
                    return Err("dependency does not publish live object contracts".into());
                }
                for view in objects.views().filter(|view| {
                    addresses.as_ref().is_none_or(|addresses| {
                        objects.results().any(|result| {
                            result.identity == view.identity
                                && addresses.contains(result.address.as_str())
                        })
                    })
                }) {
                    let plan = match plans.entry(view.identity.clone()) {
                        std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                        std::collections::btree_map::Entry::Vacant(entry) => {
                            entry.insert(yog_script_analyze::describe_object_interface_slots(
                                &view.identity,
                                &all,
                            )?)
                        }
                    };
                    allowed
                        .entry(view.identity.clone())
                        .or_default()
                        .insert((*provider).to_owned());
                    lineage.insert(plan.identity.clone(), plan.receiver.clone());
                    // Inheritance does not grant an independent receiver.
                    // Require this provider's exact checked template for
                    // each interface in its declaring lineage.
                    for inherited in &plan.lineage {
                        let ty = match lineage.entry(inherited.clone()) {
                            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(
                                yog_script_analyze::describe_object_interface_slots(
                                    inherited, &all,
                                )?
                                .receiver,
                            ),
                        };
                        let yog_script_analyze::Type::Own(owner, args) = ty else {
                            return Err("missing checked object receiver".into());
                        };
                        let template = objects
                            .templates()
                            .find(|template| {
                                let qualified = template
                                    .namespace
                                    .iter()
                                    .chain(std::iter::once(&template.name))
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(".");
                                &qualified == owner && template.generics.len() == args.len()
                            })
                            .ok_or_else(|| {
                                format!("missing dependency declaration for {inherited}")
                            })?;
                        let path = object_declarations::declaration_path(template);
                        if !self.declarations.contains_key(&path) {
                            return Err(format!(
                                "native object proxy requires an authored interface: {inherited}"
                            ));
                        }
                        selected.insert(path);
                    }
                }
            }
            super::object_bindings::argument_views(&mut plans, &all)?;
            // Emit the exact checked authored contracts referenced by inputs,
            // without treating them as independently published factories.
            for plan in plans.values() {
                for inherited in &plan.lineage {
                    let ty = match lineage.entry(inherited.clone()) {
                        std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                        std::collections::btree_map::Entry::Vacant(entry) => entry.insert(
                            yog_script_analyze::describe_object_interface_slots(inherited, &all)?
                                .receiver,
                        ),
                    };
                    let yog_script_analyze::Type::Own(owner, args) = ty else {
                        return Err("missing checked object receiver".into());
                    };
                    let template = providers
                        .keys()
                        .flat_map(|provider| self.objects[*provider].templates())
                        .find(|template| {
                            let qualified = template
                                .namespace
                                .iter()
                                .chain(std::iter::once(&template.name))
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(".");
                            &qualified == owner && template.generics.len() == args.len()
                        })
                        .ok_or_else(|| format!("missing dependency declaration for {inherited}"))?;
                    let path = object_declarations::declaration_path(template);
                    if !self.declarations.contains_key(&path) {
                        return Err(format!(
                            "native object proxy requires an authored interface: {inherited}"
                        ));
                    }
                    selected.insert(path);
                }
            }
            let mut proxies = super::object_bindings::render_proxies(&plans, &allowed, &lineage)?;
            let local_owners =
                super::object_bindings::local::plan(snapshot, &plans, &lineage, declarations)?;
            for (simple, identity) in &local_owners.owners {
                if proxies
                    .owners
                    .insert(simple.clone(), identity.clone())
                    .is_some_and(|previous| previous != *identity)
                {
                    return Err("conflicting local and dependency owner interfaces".into());
                }
            }
            proxies.code.push_str(&local_owners.code);
            for (provider, addresses) in providers {
                let objects = &self.objects[*provider];
                let requests = self
                    .object_requests
                    .get(*provider)
                    .ok_or("missing verified object request snapshot")?;
                proxies.attach_factories(provider, objects, requests, addresses.as_ref());
            }
            Ok((proxies, selected, local_owners))
        };
        let (proxies, selected, local_owners) =
            plan().map_err(|detail| super::native_error("<object-proxies>", detail))?;
        // Promote the exact selected interface files for native trait
        // emission. Their checked syntax and types do not change.
        let declarations = declarations
            .iter()
            .filter(|(name, _)| !selected.contains(*name))
            .map(|(name, source)| (name.clone(), source.clone()))
            .collect();
        let authored = lower_checked_snapshot(
            &snapshot.checked,
            None,
            &self.plans,
            &declarations,
            &self.local,
            ObjectLowering {
                proxies: ordinary.then_some(&proxies),
                interfaces: Some(&proxies.owners),
                promoted: Some(&local_owners),
                generated_interfaces: Some(&selected),
            },
        )?;
        Ok(super::NativeObjectConsumer { authored, proxies })
    }

    pub fn unsupported(&self) -> &BTreeMap<String, String> {
        &self.unsupported
    }

    /// The editor reads the same manifest and snapshots; it never relies on
    /// possibly stale declarations left by an earlier build.
    pub fn read_manifest(root: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(root.join(yog_ids::file::MANIFEST)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.to_string()),
        };
        let manifest = yog_data::schema::from_toml::<ManifestFile>(&text)
            .map_err(|error| format!("{error:?}"))?;
        let mut imports = Self::read(
            root,
            manifest
                .value
                .script
                .as_ref()
                .map_or(&[], |script| script.imports.as_slice()),
        )?;
        for entry in DependencyImportSnapshot::read_cache(root, &text)? {
            imports.add_dependency(&entry.mod_id, &entry.metadata)?;
        }
        Ok(imports)
    }

    pub fn is_empty(&self) -> bool {
        self.declarations.is_empty()
    }

    pub fn declarations(&self) -> BTreeMap<&str, &str> {
        self.declarations
            .iter()
            .map(|(name, source)| (name.as_str(), source.as_str()))
            .collect()
    }

    /// Reuse the canonical declaration generator for the JVM's currently
    /// supported exact value contracts. Native-only object/host declarations
    /// must never become unimplemented Java stubs.
    pub fn jvm_imports(&self) -> Result<JvmImports, String> {
        let supported = self
            .plans
            .iter()
            .filter(|plan| yog_script_java::supports_verified_import(&plan.generated.binding));
        let declarations = super::project::import_declarations_with_objects(
            supported.clone(),
            std::iter::empty(),
        )?;
        let enums = supported
            .clone()
            .flat_map(|plan| &plan.generated.binding.enums)
            .map(|item| (item.name.clone(), item.clone()))
            .collect::<BTreeMap<_, _>>()
            .into_values()
            .collect();
        let records = supported
            .flat_map(|plan| &plan.generated.binding.records)
            .map(|record| (record.name.clone(), record.clone()))
            .collect::<BTreeMap<_, _>>()
            .into_values()
            .collect();
        let sources = declarations
            .into_iter()
            .map(|(name, source)| {
                let name = name
                    .strip_suffix(".ys")
                    .expect("generated declaration suffix");
                (
                    format!("{}/{name}.g.ys", yog_ids::project::SCRIPT_IMPORTS),
                    source,
                )
            })
            .collect();
        Ok(JvmImports {
            sources,
            records,
            enums,
        })
    }

    pub fn editor_sources(&self) -> Vec<(String, String)> {
        self.declarations()
            .into_iter()
            .map(|(name, source)| {
                let generated = name
                    .strip_suffix(".ys")
                    .expect("generated declaration suffix");
                (
                    format!("{}/{generated}.g.ys", yog_ids::project::SCRIPT_IMPORTS),
                    source.to_owned(),
                )
            })
            .collect()
    }

    pub fn lower(&self, files: &[NativeSource<'_>]) -> Result<RustSource, Vec<Diagnostic>> {
        self.lower_with_declarations(files, &BTreeMap::new())
    }

    /// Additional generated source declarations are checked in the same graph.
    /// They are not native Rust units and are not republished as dependency imports.
    pub fn lower_with_declarations(
        &self,
        files: &[NativeSource<'_>],
        generated: &BTreeMap<String, String>,
    ) -> Result<RustSource, Vec<Diagnostic>> {
        let mut declarations = self.declarations.clone();
        for (name, source) in generated {
            if declarations.insert(name.clone(), source.clone()).is_some() {
                return Err(super::native_error(
                    name,
                    "generated declaration collides with import",
                ));
            }
        }
        let snapshot = check_snapshot(files, &declarations)?;
        object_declarations::verify(&snapshot, &declarations, self.objects.values())
            .map_err(|detail| super::native_error("<imports>", detail))?;
        // Resolve via checked method identity, not source text or a failed
        // native emission. Other providers/views remain declaration-only.
        let called: BTreeSet<_> = snapshot
            .checked
            .iter()
            .filter(|(file, _)| !declarations.contains_key(file.name))
            .flat_map(|(_, unit)| unit.types.method_uses())
            .filter(|method| {
                method.owner_arity == 0
                    && method.overload == 0
                    && method.generics == 0
                    && !method.extension
                    && method.rest_from.is_none()
            })
            .filter_map(|method| Some((method.owner.as_deref()?, method.name.as_str())))
            .collect();
        let mut providers = BTreeMap::new();
        for (provider, requests) in &self.object_requests {
            let addresses: BTreeSet<_> = requests
                .iter()
                .filter_map(|(address, request)| {
                    let request = request.as_ref().ok()?;
                    called
                        .contains(&(request.class_name.as_str(), request.method_name.as_str()))
                        .then_some(address.as_str())
                })
                .collect();
            if !addresses.is_empty() {
                providers.insert(provider.as_str(), Some(addresses));
            }
        }
        if providers.is_empty() {
            return lower_checked_snapshot(
                &snapshot.checked,
                None,
                &self.plans,
                &declarations,
                &self.local,
                ObjectLowering::default(),
            );
        }
        self.lower_selected_objects(&snapshot, &providers, true, &declarations)
            .map(|consumer| consumer.authored)
    }
}

fn metadata_path(root: &Path, name: &str) -> Result<std::path::PathBuf, String> {
    if name.contains(['\\', ':']) || name.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err(format!(
            "script.imports: {name:?} must be a project-relative metadata path using '/'"
        ));
    }
    let path = root
        .join(name)
        .canonicalize()
        .map_err(|error| format!("script.imports: {name}: {error}"))?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(format!(
            "script.imports: {name:?} must reference a file inside the project"
        ));
    }
    Ok(path)
}
