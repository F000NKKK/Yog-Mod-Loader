//! Local Rust source contracts. They never cross the service wire or grant
//! new host authority: the generated native unit receives ordinary Rust
//! function pointers from the mod crate, with exact SDK borrow types.
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::Path,
};
use syn::{FnArg, Item, Pat, ReturnType, Type, Visibility};
use yog_ids::project::{
    SCRIPT_EXPORT_ATTRIBUTE, SCRIPT_LOCAL_CLASS, SCRIPT_LOCAL_EXPORTS, SCRIPT_NATIVE_HOST,
    SCRIPT_ROOT,
};

#[derive(Default, Debug)]
pub struct LocalBindings {
    contracts: BTreeMap<String, Vec<Method>>,
    legacy: bool,
}

#[derive(Debug)]
struct Method {
    rust: String,
    path: String,
    script: String,
    parameters: Vec<(String, Value)>,
    result: Value,
}

#[derive(Debug)]
struct Value {
    rust: &'static str,
    script: &'static str,
}

impl LocalBindings {
    pub fn read(root: &Path) -> Result<Self, String> {
        // A pre-existing Rust root or host-owned legacy adapter retains
        // its original source layout. The convention belongs only to Mod.ys.
        if !root.join(SCRIPT_ROOT).is_file()
            || root.join("src/lib.rs").exists()
            || root.join("src/native/entrypoint.rs").exists()
        {
            return Ok(Self::default());
        }
        let project = root.canonicalize().map_err(|error| error.to_string())?;
        let mut bindings = Self::default();
        let host = project.join(SCRIPT_NATIVE_HOST);
        if host.is_file() {
            bindings.discover(&project, &host, "native", true, &mut BTreeSet::new())?;
        }
        let legacy = project.join(SCRIPT_LOCAL_EXPORTS);
        if legacy.is_file() {
            if !bindings.is_empty() {
                return Err(
                    "legacy native exports and direct script exports cannot be mixed".into(),
                );
            }
            let source = read_inside(&project, &legacy)?;
            bindings =
                Self::parse(&source).map_err(|error| format!("{SCRIPT_LOCAL_EXPORTS}: {error}"))?;
        }
        Ok(bindings)
    }

    /// Follow the actual authored Rust module graph, including #[path].
    /// A declaration in a loose, uncompiled file never becomes a contract.
    fn discover(
        &mut self,
        project: &Path,
        file: &Path,
        module: &str,
        explicit_path: bool,
        visiting: &mut BTreeSet<std::path::PathBuf>,
    ) -> Result<(), String> {
        let canonical = file
            .canonicalize()
            .map_err(|error| format!("{}: {error}", file.display()))?;
        if !visiting.insert(canonical.clone()) {
            return Err(format!("recursive Rust module: {}", file.display()));
        }
        let source = read_inside(project, &canonical)?;
        let parsed =
            syn::parse_file(&source).map_err(|error| format!("{}: {error}", file.display()))?;
        let base = file.parent().ok_or("Rust module has no parent")?;
        let directory =
            if explicit_path || file.file_name().and_then(|name| name.to_str()) == Some("mod.rs") {
                base.to_owned()
            } else {
                base.join(file.file_stem().ok_or("Rust module has no stem")?)
            };
        self.discover_items(project, &parsed.items, module, base, &directory, visiting)?;
        visiting.remove(&canonical);
        Ok(())
    }

    fn discover_items(
        &mut self,
        project: &Path,
        items: &[Item],
        module: &str,
        base: &Path,
        directory: &Path,
        visiting: &mut BTreeSet<std::path::PathBuf>,
    ) -> Result<(), String> {
        for item in items {
            match item {
                Item::Fn(function) => {
                    let markers = function
                        .attrs
                        .iter()
                        .filter(|attr| {
                            let segments = &attr.path().segments;
                            (segments.len() == 1
                                || (segments.len() == 2 && segments[0].ident == "yog_api"))
                                && segments
                                    .last()
                                    .is_some_and(|part| part.ident == SCRIPT_EXPORT_ATTRIBUTE)
                        })
                        .collect::<Vec<_>>();
                    if markers.is_empty() {
                        continue;
                    }
                    if markers.len() != 1 {
                        return Err("duplicate script_export attribute".into());
                    }
                    let owner = markers[0]
                        .parse_args::<syn::Ident>()
                        .map_err(|error| error.to_string())?
                        .to_string();
                    if !owner.as_bytes()[0].is_ascii_uppercase()
                        || !owner.bytes().all(|b| b.is_ascii_alphanumeric())
                    {
                        return Err("script_export owner must be a PascalCase identifier".into());
                    }
                    if owner == SCRIPT_LOCAL_CLASS {
                        return Err("script_export must name a component, not NativeExports".into());
                    }
                    let method = Self::method(function, module, true)?;
                    let methods = self.contracts.entry(owner.clone()).or_default();
                    if methods
                        .iter()
                        .any(|existing| existing.script == method.script)
                    {
                        return Err(format!("duplicate local export {owner}.{}", method.script));
                    }
                    methods.push(method);
                    methods.sort_unstable_by(|a, b| a.rust.cmp(&b.rust));
                }
                Item::Mod(child) => {
                    // Only unconditional modules may expose a portable local
                    // contract; cfg-specific implementations remain Rust-only.
                    if child
                        .attrs
                        .iter()
                        .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
                    {
                        continue;
                    }
                    let name = child.ident.to_string();
                    let nested = format!("{module}::{name}");
                    if let Some((_, items)) = &child.content {
                        let dir = directory.join(&name);
                        self.discover_items(project, items, &nested, &dir, &dir, visiting)?;
                        continue;
                    }
                    let explicit = child.attrs.iter().find(|attr| attr.path().is_ident("path"));
                    let path = if let Some(attr) = explicit {
                        if let syn::Meta::NameValue(meta) = &attr.meta
                            && let syn::Expr::Lit(expr) = &meta.value
                            && let syn::Lit::Str(value) = &expr.lit
                        {
                            base.join(value.value())
                        } else {
                            return Err("unsupported Rust module path".into());
                        }
                    } else {
                        let flat = directory.join(format!("{name}.rs"));
                        let nested = directory.join(&name).join("mod.rs");
                        match (flat.is_file(), nested.is_file()) {
                            (true, false) => flat,
                            (false, true) => nested,
                            (true, true) => return Err(format!("ambiguous Rust module {name}")),
                            (false, false) => {
                                return Err(format!(
                                    "missing Rust module {name} in {}",
                                    directory.display()
                                ));
                            }
                        }
                    };
                    self.discover(project, &path, &nested, explicit.is_some(), visiting)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn parse(source: &str) -> Result<Self, String> {
        let file = syn::parse_file(source).map_err(|error| error.to_string())?;
        if !file.attrs.is_empty() {
            return Err("local exports cannot have file-level attributes".into());
        }
        let mut methods = Vec::new();
        let mut names = BTreeSet::new();
        for item in file.items {
            let Item::Fn(function) = item else { continue };
            if matches!(function.vis, Visibility::Inherited) {
                continue;
            }
            let method = Self::method(&function, "native_exports", false)?;
            if !names.insert(method.script.clone()) {
                return Err(format!("duplicate local export {}", method.script));
            }
            methods.push(method);
        }
        methods.sort_unstable_by(|a, b| a.rust.cmp(&b.rust));
        let contracts = if methods.is_empty() {
            BTreeMap::new()
        } else {
            BTreeMap::from([(SCRIPT_LOCAL_CLASS.to_owned(), methods)])
        };
        Ok(Self {
            contracts,
            legacy: true,
        })
    }

    fn method(function: &syn::ItemFn, module: &str, direct: bool) -> Result<Method, String> {
        let sig = &function.sig;
        if !(matches!(&function.vis, Visibility::Public(_))
            || matches!(&function.vis, Visibility::Restricted(restricted) if restricted.path.is_ident("crate")))
            || function.attrs.iter().any(|attr| {
                !attr.path().is_ident("doc")
                    && !(direct
                        && attr
                            .path()
                            .segments
                            .last()
                            .is_some_and(|part| part.ident == "script_export"))
            })
            || sig.constness.is_some()
            || sig.asyncness.is_some()
            || !matches!(sig.safety, syn::Safety::Default)
            || sig.abi.is_some()
            || sig.variadic.is_some()
            || !sig.generics.params.is_empty()
            || sig.generics.where_clause.is_some()
        {
            return Err(format!("unsupported local export {}", sig.ident));
        }
        let rust = sig.ident.to_string();
        let script = script_name(&rust)?;
        let parameters = sig
            .inputs
            .iter()
            .map(|arg| {
                let FnArg::Typed(item) = arg else {
                    return Err("local exports require named parameters".into());
                };
                let Pat::Ident(name) = item.pat.as_ref() else {
                    return Err("local exports require named parameters".into());
                };
                if !item.attrs.is_empty() || name.by_ref.is_some() || name.subpat.is_some() {
                    return Err("local exports require plain parameters".into());
                }
                Ok((name.ident.to_string(), value(&item.ty, true)?))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let result = match &sig.output {
            ReturnType::Default => Value {
                rust: "()",
                script: "void",
            },
            ReturnType::Type(_, ty) => value(ty, false)?,
        };
        let path = format!("{module}::{rust}");
        Ok(Method {
            rust,
            path,
            script,
            parameters,
            result,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.contracts.is_empty()
    }
    pub fn legacy(&self) -> bool {
        self.legacy && !self.is_empty()
    }
    pub(super) fn owners(&self) -> BTreeSet<&str> {
        self.contracts.keys().map(String::as_str).collect()
    }

    pub fn declarations(&self) -> BTreeMap<String, String> {
        self.contracts.iter().map(|(owner, methods)| {
            let mut source = format!(
                "// Automatically generated from authored Rust signatures. Native target only.\nusing Yog;\nusing System.DependencyInjection;\n[Intrinsic]\npublic static class {owner} {{\n"
            );
            for method in methods {
                let parameters = method.parameters.iter().map(|(name, ty)| format!("{} {name}", ty.script)).collect::<Vec<_>>().join(", ");
                let _ = writeln!(source, "    public static {} {}({parameters});", method.result.script, method.script);
            }
            source.push_str("}\n");
            (format!("{owner}.ys"), source)
        }).collect()
    }

    #[cfg(test)]
    fn declaration(&self) -> Option<(String, String)> {
        self.declarations().into_iter().next()
    }

    pub(super) fn native_source(&self) -> String {
        let mut out = String::new();
        for (owner, methods) in &self.contracts {
            let (bindings, storage, bind) = binding_names(owner);
            let _ = writeln!(
                out,
                "// Typed local Rust methods for {owner}. No service wire.\npub struct {bindings} {{"
            );
            for method in methods {
                let parameters = method
                    .parameters
                    .iter()
                    .map(|(_, ty)| ty.rust)
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    out,
                    "    pub {}: fn({parameters}) -> {},",
                    method.rust, method.result.rust
                );
            }
            let _ = writeln!(
                out,
                "}}\n#[allow(non_upper_case_globals)]\nstatic {storage}: ::std::sync::OnceLock<{bindings}> = ::std::sync::OnceLock::new();\n#[allow(non_snake_case, non_upper_case_globals)]\npub fn {bind}(bindings: {bindings}) {{\n    assert!({storage}.set(bindings).is_ok(), \"local native methods already bound\");\n}}\npub struct Ys{owner};\nimpl Ys{owner} {{"
            );
            for method in methods {
                let parameters = method
                    .parameters
                    .iter()
                    .map(|(name, ty)| format!("v_{name}: {}", ty.rust))
                    .collect::<Vec<_>>()
                    .join(", ");
                let args = method
                    .parameters
                    .iter()
                    .map(|(name, _)| format!("v_{name}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    out,
                    "    #[allow(non_snake_case)]\n    pub fn ys_{}({parameters}) -> {} {{\n        ({storage}.get().expect(\"local native methods not bound\").{})({args})\n    }}",
                    method.script, method.result.rust, method.rust
                );
            }
            out.push_str("}\n");
        }
        out
    }

    /// Exact Rust function pointers to the original implementations, not wrappers.
    pub fn root_binding(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "        static BIND_NATIVE_EXPORTS: ::std::sync::Once = ::std::sync::Once::new();\n        BIND_NATIVE_EXPORTS.call_once(|| {\n",
        );
        for (owner, methods) in &self.contracts {
            let (bindings, _, bind) = binding_names(owner);
            let _ = writeln!(
                out,
                "            yog_script_native::{bind}(yog_script_native::{bindings} {{"
            );
            for method in methods {
                let _ = writeln!(out, "                {}: {},", method.rust, method.path);
            }
            out.push_str("            });\n");
        }
        out.push_str("        });\n");
        out
    }
}

fn binding_names(owner: &str) -> (String, String, String) {
    if owner == SCRIPT_LOCAL_CLASS {
        (
            "NativeExportBindings".into(),
            "NATIVE_EXPORTS".into(),
            "bind_native_exports".into(),
        )
    } else {
        (
            format!("{owner}Bindings"),
            format!("LOCAL_BINDINGS_{owner}"),
            format!("bind_{owner}"),
        )
    }
}

fn read_inside(project: &Path, path: &Path) -> Result<String, String> {
    let path = path.canonicalize().map_err(|error| error.to_string())?;
    if !path.starts_with(project) {
        return Err(format!(
            "Rust module outside mod project: {}",
            path.display()
        ));
    }
    fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))
}

fn script_name(rust: &str) -> Result<String, String> {
    let mut result = String::new();
    for part in rust.split('_') {
        if part.is_empty()
            || !part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            return Err(format!("local export {rust} must use snake_case"));
        }
        result.push(part.as_bytes()[0].to_ascii_uppercase() as char);
        result.push_str(&part[1..]);
    }
    if !result
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
    {
        return Err(format!("invalid local export {rust}"));
    }
    Ok(result)
}

fn value(ty: &Type, parameter: bool) -> Result<Value, String> {
    let path_name = |ty: &Type| -> Option<String> {
        let Type::Path(path) = ty else { return None };
        if path.qself.is_some()
            || path
                .path
                .segments
                .iter()
                .any(|part| !matches!(part.arguments, syn::PathArguments::None))
        {
            return None;
        }
        Some(
            path.path
                .segments
                .iter()
                .map(|part| part.ident.to_string())
                .collect::<Vec<_>>()
                .join("::"),
        )
    };
    let pair = match ty {
        Type::Reference(reference) if parameter && reference.lifetime.is_none() => {
            let path = path_name(&reference.elem).unwrap_or_default();
            match (path.as_str(), reference.mutability.is_some()) {
                ("Registry" | "yog_api::Registry", true) => {
                    ("&mut yog_api::Registry", "ref Registry")
                }
                ("ContainerBuilder" | "yog_api::di::ContainerBuilder", true) => {
                    ("&mut yog_api::di::ContainerBuilder", "ref ContainerBuilder")
                }
                ("Scope" | "yog_api::di::Scope", false) => ("&yog_api::di::Scope", "in Scope"),
                ("str", false) => ("&str", "string"),
                _ => return Err("unsupported local export reference".into()),
            }
        }
        Type::Tuple(tuple) if !parameter && tuple.elems.is_empty() => ("()", "void"),
        _ => match path_name(ty).as_deref() {
            Some("bool") => ("bool", "bool"),
            Some("i8") => ("i8", "i8"),
            Some("i16") => ("i16", "i16"),
            Some("u16") => ("u16", "u16"),
            Some("i32") => ("i32", "i32"),
            Some("i64") => ("i64", "i64"),
            Some("u8") => ("u8", "u8"),
            Some("u32") => ("u32", "u32"),
            Some("u64") => ("u64", "u64"),
            Some("f32") => ("f32", "f32"),
            Some("f64") => ("f64", "f64"),
            _ => return Err("unsupported local export value type".into()),
        },
    };
    Ok(Value {
        rust: pair.0,
        script: pair.1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{NativeSource, ProjectImports};

    #[test]
    fn exact_contract_and_native_root_are_generated_from_rust() {
        let local = LocalBindings::parse(
            r#"
use yog_api::{Registry, di::{ContainerBuilder, Scope}};
pub(crate) fn configure_services(builder: &mut ContainerBuilder) {}
pub(crate) fn register_content(registry: &mut Registry, services: &Scope) {}
pub fn read_seed(services: &Scope) -> i32 { 42 }
pub fn add_signed(value: i64, other: i64) -> i64 { value + other }
fn private_helper() {}
"#,
        )
        .unwrap();
        let (_, declaration) = local.declaration().unwrap();
        assert!(
            declaration.contains("void RegisterContent(ref Registry registry, in Scope services);")
        );
        assert!(!declaration.contains("private_helper"));
        let rust = local.native_source();
        assert!(
            rust.contains(
                "register_content: fn(&mut yog_api::Registry, &yog_api::di::Scope) -> ()"
            )
        );
        assert!(
            local
                .root_binding()
                .contains("read_seed: native_exports::read_seed")
        );
        let root = std::env::temp_dir().join(format!("yog-local-bindings-{}", std::process::id()));
        fs::create_dir_all(root.join("src/native")).unwrap();
        let source = r#"
using Yog;
using System.DependencyInjection;
public sealed class Mod {
  public static void ConfigureServices(ref ContainerBuilder builder) {
    NativeExports.ConfigureServices(ref builder);
  }
  public static void Register(ref Registry registry, in Scope services) {
    if (NativeExports.ReadSeed(in services) == 42) {
      NativeExports.RegisterContent(ref registry, in services);
    }
  }
}
"#;
        fs::write(root.join(SCRIPT_ROOT), source).unwrap();
        fs::write(
            root.join(SCRIPT_LOCAL_EXPORTS),
            r#"
pub(crate) fn configure_services(builder: &mut yog_api::di::ContainerBuilder) {}
pub(crate) fn register_content(registry: &mut yog_api::Registry, services: &yog_api::di::Scope) {}
pub fn read_seed(services: &yog_api::di::Scope) -> i32 { 42 }
"#,
        )
        .unwrap();
        let imports = ProjectImports::read(&root, &[]).unwrap();
        let files = [NativeSource {
            name: SCRIPT_ROOT,
            text: source,
        }];
        let generated = imports
            .lower(&files)
            .unwrap_or_else(|errors| panic!("{errors:?}"));
        assert!(generated.script_entrypoint());
        assert!(generated.requires_sdk() && generated.requires_di());
        assert!(
            generated
                .code
                .contains("YsNativeExports::ys_ConfigureServices(&mut *v_builder)")
        );
        assert!(
            generated
                .code
                .contains("YsNativeExports::ys_RegisterContent(&mut *v_registry, v_services)")
        );
        let invalid = source.replace("ref registry, in services", "registry, in services");
        assert!(
            imports
                .lower(&[NativeSource {
                    name: SCRIPT_ROOT,
                    text: &invalid
                }])
                .is_err()
        );
        assert!(
            imports
                .editor_sources()
                .iter()
                .any(|(name, _)| name.ends_with("NativeExports.g.ys"))
        );
        fs::write(root.join("src/lib.rs"), "").unwrap();
        assert!(ProjectImports::read(&root, &[]).unwrap().is_empty());
        fs::remove_file(root.join(SCRIPT_ROOT)).unwrap();
        assert!(ProjectImports::read(&root, &[]).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn direct_contract_uses_only_the_actual_module_graph_and_refreshes() {
        let root = std::env::temp_dir().join(format!("yog-direct-graph-{}", std::process::id()));
        fs::create_dir_all(root.join("src/native/feature")).unwrap();
        fs::write(root.join(SCRIPT_ROOT), "").unwrap();
        fs::write(root.join(SCRIPT_NATIVE_HOST), r#"#[path="feature/entry.rs"] pub mod actual; pub mod inline { #[yog_api::script_export(InlineHost)] pub fn read() -> i16 {0} }"#).unwrap();
        fs::write(root.join("src/native/feature/entry.rs"), "pub mod child;").unwrap();
        fs::write(
            root.join("src/native/feature/child.rs"),
            "#[yog_api::script_export(FeatureHost)] pub fn touch(value: u16) -> u16 {value}",
        )
        .unwrap();
        fs::write(
            root.join("src/native/loose.rs"),
            "#[yog_api::script_export(LooseHost)] pub fn ignored() {}",
        )
        .unwrap();
        let first = LocalBindings::read(&root).unwrap();
        assert_eq!(first.owners().len(), 2);
        assert!(
            first
                .root_binding()
                .contains("native::actual::child::touch")
        );
        assert!(first.root_binding().contains("native::inline::read"));
        assert!(!first.root_binding().contains("ignored"));
        fs::write(
            root.join("src/native/feature/child.rs"),
            "#[yog_api::script_export(FeatureHost)] pub fn renamed(value: i8) -> i8 {value}",
        )
        .unwrap();
        let next = LocalBindings::read(&root).unwrap();
        assert!(
            next.root_binding()
                .contains("native::actual::child::renamed")
        );
        assert!(!next.root_binding().contains("touch"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_ambiguous_or_unchecked_native_signatures() {
        for source in [
            "pub unsafe fn run() {}",
            "pub async fn run() {}",
            "pub fn run<T>(value: T) {}",
            "#[cfg(unix)] pub fn run() {}",
            "pub fn run(value: &mut i32) {}",
            "pub fn run(value: &yog_api::Registry) {}",
            "pub fn run() -> & 'static str { \"x\" }",
            "pub fn x_1() {} pub fn x1() {}",
            "pub(super) fn run() {}",
        ] {
            assert!(LocalBindings::parse(source).is_err(), "{source}");
        }
    }
}
