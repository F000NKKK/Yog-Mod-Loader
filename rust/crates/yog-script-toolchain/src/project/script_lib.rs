//! The crate root `yog build` writes when there is no authored `src/lib.rs`.
//! Script owns its registration; an optional native host supplies the Rust
//! adapters that still need direct access to the game SDK.

use std::fmt::Write as _;
use std::path::Path;

use yog_codegen::{Header, Regenerate};
use yog_codegen_rust::Rust;

use crate::project::manifest::{RUST_LIB, SOURCES_DIR};

/// The generated root's file, under `obj/generated/`.
const FILE: &str = "mod.g.rs";

/// The optional native game-SDK adapter module. A directory module
/// preserves Rust's normal nested module resolution under `#[path]`.
const NATIVE_HOST: &str = yog_ids::project::SCRIPT_NATIVE_HOST;

/// An explicit host-owned registration adapter for complex native
/// lifecycles or manually managed screen ownership. Not a crate root.
const NATIVE_ENTRYPOINT: &str = "native/entrypoint.rs";

/// The mod's crate root, as the generated `Cargo.toml` (in `obj/`) names
/// it: its own `src/lib.rs`, or the generated one.
pub fn lib_path(root: &Path) -> String {
    if has_rust(root) {
        format!("../{SOURCES_DIR}/{RUST_LIB}")
    } else {
        format!("{}/{FILE}", generated_dir())
    }
}

/// Whether the mod owns its crate root (and therefore its registration).
pub fn has_rust(root: &Path) -> bool {
    root.join(SOURCES_DIR).join(RUST_LIB).is_file()
}

pub(crate) fn has_native_entrypoint(root: &Path) -> bool {
    root.join(SOURCES_DIR).join(NATIVE_ENTRYPOINT).is_file()
}

/// The generated root's file in the mod at `root` (what cleaning up
/// generated code leaves alone).
pub fn root_file(root: &Path) -> std::path::PathBuf {
    root.join(yog_ids::project::OBJ)
        .join(generated_dir())
        .join(FILE)
}

/// Writes the generated root when the mod has no `src/lib.rs` (only when
/// it changed); `content`: whether the build generated content code.
pub(crate) fn write(
    root: &Path,
    content: bool,
    native: crate::script::native::NativeUnit,
) -> Result<(), String> {
    if has_rust(root) {
        return Ok(());
    }
    let file = root_file(root);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let registration = if matches!(native, crate::script::native::NativeUnit::ScriptRoot { .. }) {
        Registration::ScriptRoot(script_views(root))
    } else if has_native_entrypoint(root) {
        Registration::HostOwned
    } else {
        Registration::Automatic(script_views(root))
    };
    let (local_binding, legacy_local) = if matches!(registration, Registration::ScriptRoot(_)) {
        let local = yog_script_build::native::LocalBindings::read(root)?;
        (local.root_binding(), local.legacy())
    } else {
        (String::new(), false)
    };
    let modules = RootModules {
        content,
        resources: root.join(crate::yres::GENERATED_FILE).is_file(),
        host: root.join(NATIVE_HOST).is_file(),
        registration,
        local_binding,
        legacy_local,
    };
    crate::write_if_changed(&file, source(&modules, native))
}

/// `generated`: [`yog_ids::project::GENERATED`] under `obj/`.
fn generated_dir() -> &'static str {
    let obj = yog_ids::project::OBJ;
    yog_ids::project::GENERATED
        .strip_prefix(obj)
        .map_or(yog_ids::project::GENERATED, |p| {
            p.trim_start_matches(yog_ids::sep::PATH)
        })
}

/// Generated native adapters available for the authored Yog Script views.
fn script_views(root: &Path) -> Vec<String> {
    crate::ui::yui::find_yui_files(&root.join(SOURCES_DIR))
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            let element = crate::ui::yui::parse_xml(&text).ok()?;
            let name = crate::ui::yui::include_name(root, path);
            let adapter = root
                .join(yog_ids::project::GENERATED)
                .join(format!("{name}.g.rs"));
            (adapter.is_file()
                && element.name == yog_ids::yui::SCREEN
                && crate::ui::vm::script::selected(&element).ok()?
                && crate::ui::vm::script::automatic_registration(&element).ok()?)
            .then_some(name)
        })
        .collect()
}

enum Registration {
    Automatic(Vec<String>),
    HostOwned,
    ScriptRoot(Vec<String>),
}

struct RootModules {
    content: bool,
    resources: bool,
    host: bool,
    registration: Registration,
    local_binding: String,
    legacy_local: bool,
}

fn source(modules: &RootModules, native: crate::script::native::NativeUnit) -> String {
    let mut code = HEADER.comment::<Rust>();
    code.push_str("//! Generated mod registration for Yog Script and native adapters.\n\n");
    if modules.resources {
        code.push_str("yog_api::resources!();\n\n");
    }
    if modules.content {
        code.push_str("yog_api::content!();\n\n");
    }
    if modules.host {
        let path = format!("../../{NATIVE_HOST}");
        let _ = writeln!(code, "#[path = {path:?}]\nmod native;");
        // Only deliberately visible names leave the adapter module. A
        // host may have no public exports, so the generated glob alone
        // is exempt from that otherwise useful diagnostic.
        code.push_str("#[allow(unused_imports, reason = \"the native adapter may export no names\")]\npub use native::*;\n\n");
    }
    if modules.legacy_local {
        let path = format!("../../{}", yog_ids::project::SCRIPT_LOCAL_EXPORTS);
        let _ = writeln!(code, "#[path = {path:?}]\nmod native_exports;\n");
    }
    match &modules.registration {
        Registration::Automatic(views) => automatic(&mut code, views, modules.host, native),
        Registration::ScriptRoot(views) => {
            script_root(&mut code, views, native, &modules.local_binding)
        }
        Registration::HostOwned => host_owned(&mut code, native),
    }
    code.push_str("    }\n}\n\nyog_api::export_mod!(ScriptMod);\n");
    code
}

fn register_header(code: &mut String, registry: &str) {
    let _ = writeln!(
        code,
        "pub struct ScriptMod;\n\nimpl yog_api::Mod for ScriptMod {{\n    fn register({registry}: &mut yog_api::Registry) {{"
    );
}

fn automatic(
    code: &mut String,
    views: &[String],
    host: bool,
    native: crate::script::native::NativeUnit,
) {
    view_modules(code, views);
    let registry = if views.is_empty() && native.registration().is_none() && !host {
        "_registry"
    } else {
        "registry"
    };
    register_header(code, registry);
    register_generated(code, views, native, host);
}

fn view_modules(code: &mut String, views: &[String]) {
    for view in views {
        let module = crate::ui::vm::script::module_name(view).to_ascii_lowercase();
        let _ = writeln!(
            code,
            "mod {module} {{ include!({:?}); }}",
            format!("{view}.g.rs")
        );
    }
}

fn register_generated(
    code: &mut String,
    views: &[String],
    native: crate::script::native::NativeUnit,
    host: bool,
) {
    if let Some(statement) = native.registration() {
        let _ = writeln!(code, "        {statement}");
    }
    if host {
        code.push_str("        native::register(registry);\n");
    }
    for view in views {
        let module = crate::ui::vm::script::module_name(view).to_ascii_lowercase();
        let _ = writeln!(code, "        {module}::register(registry);");
    }
}

/// The SDK builds and validates the same composition root as for a Rust mod.
fn script_root(
    code: &mut String,
    views: &[String],
    native: crate::script::native::NativeUnit,
    local_binding: &str,
) {
    view_modules(code, views);
    code.push_str(concat!(
        "pub struct ScriptMod;\n\nimpl yog_api::Mod for ScriptMod {\n",
        "    fn configure_services(builder: &mut yog_api::di::ContainerBuilder) -> Result<(), yog_api::di::Error> {\n",
    ));
    code.push_str(local_binding);
    code.push_str(concat!(
        "        yog_script_native::YsMod::ys_ConfigureServices(builder);\n        Ok(())\n    }\n",
        "    fn register_with_services(registry: &mut yog_api::Registry, services: &yog_api::di::Scope) -> Result<(), yog_api::di::Error> {\n",
    ));
    register_generated(code, views, native, false);
    code.push_str(
        "        yog_script_native::YsMod::ys_Register(registry, services);\n        Ok(())\n",
    );
}

/// The adapter receives the generated Script registration, not a second
/// copy of the root. It controls ordering and owns all screen adapters.
/// The generated callback is guarded against duplicate or missing calls.
fn host_owned(code: &mut String, native: crate::script::native::NativeUnit) {
    let path = format!("../../{SOURCES_DIR}/{NATIVE_ENTRYPOINT}");
    let _ = writeln!(code, "#[path = {path:?}]\nmod native_entrypoint;\n");
    register_header(code, "registry");
    if let Some(statement) = native.registration() {
        code.push_str("        let mut script_registered = false;\n");
        code.push_str(
            "        native_entrypoint::register(registry, |registry: &mut yog_api::Registry| {\n",
        );
        code.push_str("            assert!(!std::mem::replace(&mut script_registered, true), \"generated Script registration called twice\");\n");
        let _ = writeln!(code, "            {statement}");
        code.push_str("        });\n");
        code.push_str("        assert!(script_registered, \"native entrypoint did not register generated Script providers\");\n");
    } else {
        code.push_str(
            "        native_entrypoint::register(registry, |_: &mut yog_api::Registry| {});\n",
        );
    }
}

#[cfg(test)]
#[path = "script_lib_tests.rs"]
mod tests;

const HEADER: Header = Header {
    tool: "`yog build`",
    source: "yog.toml",
    regenerate: Regenerate::EveryBuild,
};
