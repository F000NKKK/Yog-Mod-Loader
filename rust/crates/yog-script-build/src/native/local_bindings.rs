//! Local Rust source contracts. They never cross the service wire or grant
//! new host authority: the generated native unit receives ordinary Rust
//! function pointers from the mod crate, with exact SDK borrow types.
use std::{collections::BTreeSet, fmt::Write as _, fs, path::Path};
use syn::{FnArg, Item, Pat, ReturnType, Type, Visibility};
use yog_ids::project::{SCRIPT_LOCAL_CLASS, SCRIPT_LOCAL_EXPORTS, SCRIPT_ROOT};

#[derive(Default, Debug)]
pub struct LocalBindings {
    methods: Vec<Method>,
}

#[derive(Debug)]
struct Method {
    rust: String,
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
        let path = root.join(SCRIPT_LOCAL_EXPORTS);
        let canonical = match path.canonicalize() {
            Ok(path) => path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let project = root.canonicalize().map_err(|error| error.to_string())?;
        if !canonical.starts_with(&project) {
            return Err(format!("{SCRIPT_LOCAL_EXPORTS} is outside the mod project"));
        }
        let source = fs::read_to_string(&canonical)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(&source).map_err(|error| format!("{SCRIPT_LOCAL_EXPORTS}: {error}"))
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
            let sig = &function.sig;
            // Do not infer cfg-selected signatures, unsafe calls, or generic
            // substitutions. Rust verifies the complete pointer type again.
            if !(matches!(&function.vis, Visibility::Public(_))
                || matches!(&function.vis, Visibility::Restricted(restricted) if restricted.path.is_ident("crate")))
                || function
                    .attrs
                    .iter()
                    .any(|attr| !attr.path().is_ident("doc"))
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
            if !names.insert(script.clone()) {
                return Err(format!("duplicate local export {script}"));
            }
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
            methods.push(Method {
                rust,
                script,
                parameters,
                result,
            });
        }
        methods.sort_unstable_by(|a, b| a.rust.cmp(&b.rust));
        Ok(Self { methods })
    }

    pub fn is_empty(&self) -> bool {
        self.methods.is_empty()
    }

    pub fn declaration(&self) -> Option<(String, String)> {
        if self.is_empty() {
            return None;
        }
        let mut source = format!(
            "// Generated from {SCRIPT_LOCAL_EXPORTS}. Native target only.\nusing Yog;\nusing System.DependencyInjection;\n[Intrinsic]\npublic static class {SCRIPT_LOCAL_CLASS} {{\n"
        );
        for method in &self.methods {
            let parameters = method
                .parameters
                .iter()
                .map(|(name, ty)| format!("{} {name}", ty.script))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(
                source,
                "    public static {} {}({parameters});",
                method.result.script, method.script
            );
        }
        source.push_str("}\n");
        Some((format!("{SCRIPT_LOCAL_CLASS}.ys"), source))
    }

    pub(super) fn native_source(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "// Typed, process-local Rust exports. No service wire.\npub struct NativeExportBindings {\n",
        );
        for method in &self.methods {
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
        out.push_str("}\nstatic NATIVE_EXPORTS: ::std::sync::OnceLock<NativeExportBindings> = ::std::sync::OnceLock::new();\npub fn bind_native_exports(bindings: NativeExportBindings) {\n    assert!(NATIVE_EXPORTS.set(bindings).is_ok(), \"local native exports already bound\");\n}\n");
        let _ = writeln!(
            out,
            "pub struct Ys{SCRIPT_LOCAL_CLASS};\nimpl Ys{SCRIPT_LOCAL_CLASS} {{"
        );
        for method in &self.methods {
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
                "    #[allow(non_snake_case)]\n    pub fn ys_{}({parameters}) -> {} {{\n        (NATIVE_EXPORTS.get().expect(\"local native exports not bound\").{})({args})\n    }}",
                method.script, method.result.rust, method.rust
            );
        }
        out.push_str("}\n");
        out
    }

    /// The generated crate root binds the authored Rust functions at compile
    /// time. No dynamic symbol search or casts; a signature mismatch is a
    /// compiler error. The host can register repeatedly without rebinding.
    pub fn root_binding(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "        static BIND_NATIVE_EXPORTS: ::std::sync::Once = ::std::sync::Once::new();\n        BIND_NATIVE_EXPORTS.call_once(|| {\n            yog_script_native::bind_native_exports(yog_script_native::NativeExportBindings {\n",
        );
        for method in &self.methods {
            let _ = writeln!(
                out,
                "                {}: native_exports::{},",
                method.rust, method.rust
            );
        }
        out.push_str("            });\n        });\n");
        out
    }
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
