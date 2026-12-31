//! Generate immutable typed tables from actual checked native classes.
//! Receiver views share their owning instance and the same declaring slots.
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
use yog_codegen_ys::{
    interop::{ImportMetadata, ObjectResultContract, RequestBinding},
    object_import::ObjectImports,
};
use yog_data::Diagnostic;
use yog_script_analyze::{
    Env, ObjectClassSlots, ObjectInterface, ObjectMethodSlot, Type, ast::DeclKind,
};

use super::{NativeSource, Result, RustSource, emit, lower_project, native_error};

/// Private compiler output: authored native fragments remain unchanged; the
/// host glue is kept separate, just like service/event registration.
pub struct NativeObjectUnit {
    pub authored: RustSource,
    pub bindings: String,
    /// Exact checked local facades share the same owner and request types
    /// as the generated provider table.
    pub views: BTreeMap<String, String>,
    /// The compiler derives the dependency snapshot from the same checked
    /// slots as the provider table, never from a second manual declaration.
    pub metadata: ImportMetadata,
}

/// Lower selected concrete exported classes in one checked native unit.
/// The provider selection is internal to the toolchain, not authored import
/// metadata. Until cross-host reentry is supported, only synchronous native
/// units without SDK calls or runtime tasks can expose mutable objects.
#[doc(hidden)]
pub fn lower_object_providers(
    files: &[NativeSource<'_>],
    classes: &[&str],
) -> std::result::Result<NativeObjectUnit, Vec<Diagnostic>> {
    let authored = lower_project(files)?;
    if authored.requires_sdk()
        || authored.requires_di()
        || authored.requires_runtime()
        || !authored.providers().is_empty()
        || !authored.subscriptions().is_empty()
    {
        return Err(native_error(
            "<object-providers>",
            "object provider currently requires a synchronous native-only compilation unit",
        ));
    }
    let compile = || -> Result<NativeObjectUnit> {
        let plans = checked_bindings(files, classes)?;
        let (bindings, views) = render(&plans)?;
        let metadata = metadata(&plans)?;
        Ok(NativeObjectUnit {
            authored,
            bindings,
            views,
            metadata,
        })
    };
    compile().map_err(|detail| native_error("<object-providers>", detail))
}

/// Deduplicate declarations and live views of multiple concrete providers
/// without changing their checked method ordering or slot identity.
fn metadata(plans: &[ObjectClassSlots]) -> Result<ImportMetadata> {
    let mut views = BTreeMap::new();
    let mut templates = BTreeMap::new();
    for plan in plans {
        for view in &plan.views {
            let contract = ObjectInterface {
                identity: view.identity.clone(),
                members: view
                    .methods
                    .iter()
                    .map(|slot| slot.member.clone())
                    .collect(),
            };
            if let Some(previous) = views.insert(view.identity.clone(), contract.clone())
                && previous != contract
            {
                return Err(format!("conflicting checked object view {}", view.identity));
            }
        }
        for template in &plan.templates {
            if let Some(previous) = templates.insert(template.identity.clone(), template.clone())
                && previous != *template
            {
                return Err(format!(
                    "conflicting checked object template {}",
                    template.identity
                ));
            }
        }
    }
    Ok(ImportMetadata {
        contracts: Vec::new(),
        requests: Vec::new(),
        result_contracts: Vec::new(),
        result_layouts: Vec::new(),
        object_interfaces: Some(views.into_values().collect()),
        object_templates: Some(templates.into_values().collect()),
        object_results: None,
    })
}

fn checked_bindings(files: &[NativeSource<'_>], classes: &[&str]) -> Result<Vec<ObjectClassSlots>> {
    let declared: Vec<_> = files
        .iter()
        .map(|file| yog_script_analyze::declarations(file.name, file.text, Env::default()))
        .collect();
    let selected: BTreeSet<_> = classes.iter().copied().collect();
    if selected.is_empty() || selected.len() != classes.len() {
        return Err("object providers require distinct selected classes".into());
    }
    selected.into_iter().map(|identity| {
        let simple = identity.rsplit('.').next().ok_or("missing class name")?;
        let (index, file) = files.iter().enumerate().find(|(index, _)| declared[*index].iter().any(|decl| matches!(&decl.kind, DeclKind::Type { name, word, .. } if name.text == simple && word.text == "class"))).ok_or("object provider must be an authored class")?;
        let parsed = yog_script_analyze::parse(file.name, file.text);
        let others: Vec<_> = declared.iter().enumerate().filter_map(|(i, decls)| (i != index).then_some(decls.as_slice())).collect();
        let plan = yog_script_analyze::describe_object_class_slots(file.name, file.text, &parsed.file, &others, simple)?;
        if plan.identity != identity || plan.views.is_empty() {
            return Err("object provider must name the exact canonical class with implemented interfaces".into());
        }
        Ok(plan)
    }).collect()
}

/// Reuse native checked scalar layouts; unsupported ownership or nominal
/// storage is refused, never approximated with an untyped payload.
fn wire(ty: &Type, result: bool) -> Result<String> {
    match ty {
        Type::Void if result => Ok("()".into()),
        Type::Nullable(inner) if result => Ok(format!("Option<{}>", emit::local_scalar(inner)?)),
        Type::Array(inner, 1) => Ok(format!("Vec<{}>", emit::local_scalar(inner)?)),
        _ => Ok(emit::local_scalar(ty)?.into()),
    }
}

fn trait_layout(ty: &Type) -> Result<String> {
    let Type::Own(owner, generic_args) = ty else {
        return Err("missing checked native object declaring interface".into());
    };
    let simple = owner
        .rsplit('.')
        .next()
        .ok_or("missing native interface name")?;
    let trait_name = format!("Ys{simple}");
    if generic_args.is_empty() {
        Ok(trait_name)
    } else {
        let args = generic_args
            .iter()
            .map(|ty| wire(ty, false))
            .collect::<Result<Vec<_>>>()?;
        Ok(format!("{trait_name}<{}>", args.join(", ")))
    }
}

#[derive(PartialEq, Eq)]
struct Member {
    request: String,
    parameters: Vec<(String, String)>,
    reply: String,
    trait_name: String,
    symbol: String,
}

impl Member {
    fn new(request: String, slot: &ObjectMethodSlot) -> Result<Self> {
        let method = &slot.closed;
        if method.generics != 0
            || method.library
            || method.passes.iter().any(Option::is_some)
            || method.parameters.len() != slot.member.parameters.len()
        {
            return Err("unsupported native object method ownership or generic parameters".into());
        }
        let trait_name = trait_layout(&method.declaring_interface)?;
        let symbol = super::class::interfaces::slot_name(&slot.declaration);
        Ok(Self {
            request,
            parameters: slot
                .member
                .parameters
                .iter()
                .zip(&method.parameters)
                .map(|((name, _), ty)| Ok((name.clone(), wire(ty, false)?)))
                .collect::<Result<Vec<_>>>()?,
            reply: wire(&method.result, true)?,
            trait_name,
            symbol,
        })
    }
}

impl Member {
    // The local carrier is structural: independent generated units use
    // the same Rust types even when their private Schema names differ.
    fn local_type(&self) -> String {
        self.tuple(self.parameters.iter().map(|(_, ty)| ty.clone()))
    }

    fn local_args(&self) -> String {
        self.tuple((0..self.parameters.len()).map(|index| format!("arg_{index}")))
    }

    fn tuple(&self, parts: impl Iterator<Item = String>) -> String {
        let parts = parts.collect::<Vec<_>>();
        if parts.is_empty() {
            "()".into()
        } else {
            format!("({},)", parts.join(", "))
        }
    }
}

fn render_requests(code: &mut String, members: &BTreeMap<String, Member>) {
    for member in members.values() {
        let _ = writeln!(
            code,
            "#[derive(::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct {} {{",
            member.request
        );
        for (index, (name, ty)) in member.parameters.iter().enumerate() {
            let _ = writeln!(
                code,
                "    #[data(rename = {name:?})]\n    arg_{index}: {ty},"
            );
        }
        code.push_str("}\n");
        let local = member.local_type();
        let tuple = member.local_args();
        let fields = (0..member.parameters.len())
            .map(|index| format!("arg_{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let unpack = if member.parameters.is_empty() {
            String::new()
        } else {
            format!("let {tuple} = value; ")
        };
        let value = if member.parameters.is_empty() {
            "_value"
        } else {
            "value"
        };
        let destructure = if member.parameters.is_empty() {
            String::new()
        } else {
            format!("let Self {{ {fields} }} = value; ")
        };
        let _ = writeln!(
            code,
            "impl ::yog_api::ObjectArguments for {} {{\n    type Local = {local};\n    type Wire = Self;\n    type Pin = ();\n    fn encode({value}: Self::Local) -> Option<(Self, ())> {{ {unpack}Some((Self {{ {fields} }}, ())) }}\n    fn decode({value}: Self) -> Option<Self::Local> {{ {destructure}Some({tuple}) }}\n}}",
            member.request,
        );
    }
}

fn render(plans: &[ObjectClassSlots]) -> Result<(String, BTreeMap<String, String>)> {
    let mut code = String::new();
    let mut members = BTreeMap::<String, Member>::new();
    let mut routes = BTreeSet::new();
    for plan in plans {
        for view in &plan.views {
            for slot in &view.methods {
                let signature = slot.member.dispatch_signature();
                let index = members.len();
                use std::collections::btree_map::Entry;
                match members.entry(signature.clone()) {
                    Entry::Vacant(entry) => {
                        entry.insert(Member::new(format!("__YogObjectRequest{index}"), slot)?);
                    }
                    Entry::Occupied(entry) => {
                        let expected = entry.get();
                        if &Member::new(expected.request.clone(), slot)? != expected {
                            return Err(format!("conflicting native object slot {signature}"));
                        }
                    }
                }
                routes.insert((view.identity.as_str(), signature));
            }
        }
    }
    render_requests(&mut code, &members);
    code.push_str(
        "pub fn __yog_register_object_methods(registry: &mut ::yog_api::Registry) -> bool {\n    if !registry.__provide_object_lifetime() { return false; }\n",
    );
    for (receiver, signature) in routes {
        let member = &members[&signature];
        let _ = writeln!(
            code,
            "    if !registry.__provide_bound_object_method_with::<{}, {}>({receiver:?}, {signature:?}) {{ return false; }}",
            member.request, member.reply
        );
    }
    code.push_str("    true\n}\n");
    for plan in plans {
        let simple = plan
            .identity
            .rsplit('.')
            .next()
            .ok_or("missing native class name")?;
        let class = format!("Ys{simple}");
        let cell = format!("::yog_api::ObjectCell<{class}>");
        let table = format!("::yog_api::ObjectBindings<{cell}>");
        let _ = writeln!(
            code,
            "#[allow(non_snake_case)]\nfn __yog_table_{simple}() -> &'static {table} {{\n    static TABLE: ::std::sync::OnceLock<{table}> = ::std::sync::OnceLock::new();\n    TABLE.get_or_init(|| {{\n        let mut table = <{table}>::default();"
        );
        for view in &plan.views {
            let receiver = &view.identity;
            let _ = writeln!(code, "        assert!(table.view({receiver:?}));");
            for slot in &view.methods {
                let signature = slot.member.dispatch_signature();
                let member = &members[&signature];
                let args = (0..member.parameters.len())
                    .map(|index| format!(", args.{index}"))
                    .collect::<String>();
                let binding = if args.is_empty() { "_args" } else { "args" };
                let _ = writeln!(
                    code,
                    "        assert!(table.bind_mut::<{}, {}>({receiver:?}, {signature:?}, |instance, {binding}| <{class} as {}>::{}(instance{args})));",
                    member.local_type(),
                    member.reply,
                    member.trait_name,
                    member.symbol
                );
            }
        }
        code.push_str("        table\n    })\n}\n");
        let _ = writeln!(
            code,
            "#[allow(non_snake_case)]\npub fn __yog_publish_{simple}(contract: &str, instance: ::std::sync::Arc<{cell}>) -> Option<::yog_api::ObjectLease> {{\n    ::yog_api::__object_store().publish_bound(contract, instance, __yog_table_{simple}())\n}}\n#[allow(non_snake_case)]\npub fn __yog_own_{simple}(instance: {class}) -> ::yog_api::ObjectInstance {{\n    ::yog_api::ObjectInstance::local(<{cell}>::new(instance), __yog_table_{simple}())\n}}"
        );
    }
    let mut views = BTreeMap::new();
    let mut checked = BTreeMap::new();
    let mut lineage = BTreeMap::new();
    for plan in plans {
        for view in &plan.views {
            checked.insert(view.identity.clone(), view);
            lineage.insert(view.identity.clone(), view.receiver.clone());
        }
    }
    for (identity, root) in checked {
        let mut name = "__YogLocalView".to_owned();
        for byte in identity.bytes() {
            let _ = write!(name, "{byte:02x}");
        }
        let _ = writeln!(
            code,
            "#[derive(Clone)]\npub struct {name}(::yog_api::ObjectInstance);\nimpl {name} {{\n    pub fn from_instance(owner: ::yog_api::ObjectInstance) -> Option<Self> {{\n        owner.supports_view({identity:?}).then_some(Self(owner))\n    }}\n    pub fn owner(&self) -> &::yog_api::ObjectInstance {{ &self.0 }}\n}}"
        );
        render_view_impls(&mut code, root, &name, &members, &lineage)?;
        views.insert(identity, name);
    }
    Ok((code, views))
}

/// A native consumer compilation with the checked dependency interface
/// declarations emitted as actual traits alongside its own authored code.
pub struct NativeObjectConsumer {
    pub authored: RustSource,
    pub proxies: NativeObjectProxies,
}

type FactoryBinding = Result<(RequestBinding, String)>;
pub(super) struct ObjectFactory {
    provider: String,
    result: ObjectResultContract,
    request: RequestBinding,
}

impl ObjectFactory {
    pub(super) fn project_source(&self, views: &BTreeMap<String, String>) -> Result<String> {
        super::import_plan::object_factory(&self.provider, &self.result, &self.request, views, true)
    }
}

/// Compiler-only native consumer fragments. View names are internal Rust
/// types; all of them share the same SDK owner rather than own user state.
pub struct NativeObjectProxies {
    factories: BTreeMap<String, Result<ObjectFactory>>,
    factory_results: BTreeMap<String, (Type, bool)>,
    view_types: BTreeMap<String, Type>,
    view_lineage: Vec<(Type, Vec<Type>)>,
    pub code: String,
    pub views: BTreeMap<String, String>,
}

impl NativeObjectProxies {
    /// Generate a typed factory against this exact checked dependency.
    /// The caller emits it as a child module of the generated compilation
    /// unit. Successful replies contain the ordinary interface facade.
    #[doc(hidden)]
    pub fn factory(&self, address: &str) -> FactoryBinding {
        let factory = self
            .factories
            .get(address)
            .ok_or("missing checked live object result")?
            .as_ref()
            .map_err(Clone::clone)?;
        let source = super::import_plan::object_factory(
            &factory.provider,
            &factory.result,
            &factory.request,
            &self.views,
            false,
        )?;
        Ok((factory.request.clone(), source))
    }

    pub(super) fn factory_carriers(
        &self,
    ) -> impl Iterator<Item = super::import_plan::Carriers<'_>> {
        self.factories.values().map(|binding| {
            binding
                .as_ref()
                .ok()
                .map_or_else(Default::default, |factory| {
                    super::import_plan::Carriers::request(&factory.request)
                })
        })
    }

    pub(super) fn checked_factories(
        &self,
    ) -> impl Iterator<Item = (usize, &RequestBinding, &Type, bool, &ObjectFactory)> {
        self.factories
            .iter()
            .enumerate()
            .filter_map(|(index, (address, binding))| {
                let factory = binding.as_ref().ok()?;
                let (view, nullable) = self.factory_results.get(address)?;
                Some((index, &factory.request, view, *nullable, factory))
            })
    }

    /// A readonly loan to an inherited interface uses the same facade
    /// and existing authority. It is not a request for an independent view.
    pub(super) fn permits_readonly_loan(&self, receiver: &Type, target: &Type) -> bool {
        self.view_lineage
            .iter()
            .any(|(view, bases)| view == receiver && bases.contains(target))
    }

    pub(super) fn attach_factories(
        &mut self,
        provider: &str,
        objects: &ObjectImports,
        requests: &super::project_imports::ObjectRequests,
        addresses: Option<&BTreeSet<&str>>,
    ) {
        for result in objects.results().filter(|result| {
            addresses.is_none_or(|addresses| addresses.contains(result.address.as_str()))
        }) {
            let binding = (|| {
                let request = requests
                    .get(&result.address)
                    .ok_or("missing verified object request")?
                    .as_ref()
                    .map_err(Clone::clone)?;
                if request.address != result.address || !self.views.contains_key(&result.identity) {
                    return Err("unmatched live object request or result facade".into());
                }
                Ok(ObjectFactory {
                    provider: provider.to_owned(),
                    result: result.clone(),
                    request: request.clone(),
                })
            })();
            if binding.is_ok()
                && let Some(view) = self.view_types.get(&result.identity)
            {
                self.factory_results
                    .insert(result.address.clone(), (view.clone(), result.nullable));
            }
            self.factories.insert(result.address.clone(), binding);
        }
    }
}

pub(super) fn render_proxies(
    plans: &BTreeMap<String, yog_script_analyze::ObjectInterfaceSlots>,
    providers: &BTreeMap<String, BTreeSet<String>>,
    lineage: &BTreeMap<String, Type>,
) -> Result<NativeObjectProxies> {
    let mut members = BTreeMap::<String, Member>::new();
    let mut views = BTreeMap::new();
    let mut code = String::new();
    // The closed nominal view determines the facade type, regardless of
    // which dependency supplied the instance. Provider authorization is
    // checked separately against the exact verified set for that view.
    for (identity, plan) in plans {
        let mut name = "__YogView".to_owned();
        for byte in identity.bytes() {
            let _ = write!(name, "{byte:02x}");
        }
        views.insert(identity.clone(), name);
        for slot in &plan.methods {
            let signature = slot.member.dispatch_signature();
            let index = members.len();
            use std::collections::btree_map::Entry;
            match members.entry(signature.clone()) {
                Entry::Vacant(entry) => {
                    let request = format!("__YogProxyRequest{index}");
                    entry.insert(Member::new(request, slot)?);
                }
                Entry::Occupied(entry) => {
                    let expected = entry.get();
                    if &Member::new(expected.request.clone(), slot)? != expected {
                        return Err(format!("conflicting native object slot {signature}"));
                    }
                }
            }
        }
    }
    render_requests(&mut code, &members);
    for (identity, name) in &views {
        let root = &plans[identity];
        let allowed = providers
            .get(identity)
            .filter(|providers| !providers.is_empty())
            .ok_or("missing verified object providers")?
            .iter()
            .map(|provider| format!("owner.is_from({provider:?})"))
            .collect::<Vec<_>>()
            .join(" || ");
        let _ = writeln!(
            code,
            "#[derive(Clone)]\npub struct {name}(::yog_api::ObjectInstance);\nimpl {name} {{\n    pub fn from_owner(owner: ::yog_api::RemoteObject) -> Option<Self> {{\n        if !({allowed}) {{ return None; }}\n        Self::from_instance(::yog_api::ObjectInstance::remote(owner))\n    }}\n    pub fn from_instance(instance: ::yog_api::ObjectInstance) -> Option<Self> {{\n        instance.supports_view({identity:?}).then_some(Self(instance))\n    }}\n    pub fn owner(&self) -> &::yog_api::ObjectInstance {{ &self.0 }}\n}}"
        );
        render_view_impls(&mut code, root, name, &members, lineage)?;
    }
    Ok(NativeObjectProxies {
        factories: BTreeMap::new(),
        factory_results: BTreeMap::new(),
        view_types: plans
            .iter()
            .map(|(identity, plan)| (identity.clone(), plan.receiver.clone()))
            .collect(),
        view_lineage: plans
            .values()
            .map(|plan| {
                let bases = plan
                    .lineage
                    .iter()
                    .map(|identity| {
                        lineage
                            .get(identity)
                            .cloned()
                            .ok_or_else(|| "missing checked loan lineage".to_owned())
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok((plan.receiver.clone(), bases))
            })
            .collect::<Result<Vec<_>>>()?,
        code,
        views,
    })
}

fn render_view_impls(
    code: &mut String,
    root: &yog_script_analyze::ObjectInterfaceSlots,
    name: &str,
    members: &BTreeMap<String, Member>,
    lineage: &BTreeMap<String, Type>,
) -> Result<()> {
    let identity = &root.identity;
    // Each facade implements its exact closed trait and every inherited
    // trait, including empty markers. Calls use the root receiver's
    // authority (a derived view need not independently cast to its base).
    for inherited in &root.lineage {
        let ty = lineage
            .get(inherited)
            .ok_or_else(|| format!("missing checked inherited object declaration {inherited}"))?;
        let trait_name = trait_layout(ty)?;
        let _ = writeln!(
            code,
            "#[allow(non_snake_case)]\nimpl {trait_name} for {name} {{"
        );
        for slot in root
            .methods
            .iter()
            .filter(|slot| &slot.member.declared_by == inherited)
        {
            let signature = slot.member.dispatch_signature();
            let member = &members[&signature];
            let receiver = if slot.readonly { "&self" } else { "&mut self" };
            let params = member
                .parameters
                .iter()
                .enumerate()
                .map(|(index, (_, ty))| format!(", arg_{index}: {ty}"))
                .collect::<String>();
            let args = member.local_args();
            let _ = writeln!(
                code,
                "    fn {}({receiver}{params}) -> {} {{\n        self.0.call_method_with::<{}, {}>({identity:?}, {signature:?}, {args}).expect(\"object call failed\")\n    }}",
                member.symbol, member.reply, member.request, member.reply
            );
        }
        code.push_str("}\n");
    }
    Ok(())
}
