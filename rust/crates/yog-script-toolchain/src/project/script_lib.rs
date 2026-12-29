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
const NATIVE_HOST: &str = "native/mod.rs";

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
    let modules = RootModules {
        content,
        resources: root.join(crate::yres::GENERATED_FILE).is_file(),
        host: root.join(SOURCES_DIR).join(NATIVE_HOST).is_file(),
        views: script_views(root),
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
                && crate::ui::vm::script::selected(&element).ok()?)
            .then_some(name)
        })
        .collect()
}

struct RootModules {
    content: bool,
    resources: bool,
    host: bool,
    views: Vec<String>,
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
        let path = format!("../../{SOURCES_DIR}/{NATIVE_HOST}");
        let _ = writeln!(code, "#[path = {path:?}]\nmod native;\n");
    }
    for view in &modules.views {
        let module = crate::ui::vm::script::module_name(view).to_ascii_lowercase();
        let _ = writeln!(
            code,
            "mod {module} {{ include!({:?}); }}",
            format!("{view}.g.rs")
        );
    }
    let registry = if modules.views.is_empty() && native.registration().is_none() && !modules.host {
        "_registry"
    } else {
        "registry"
    };
    let _ = writeln!(
        code,
        "pub struct ScriptMod;\n\nimpl yog_api::Mod for ScriptMod {{\n    fn register({registry}: &mut yog_api::Registry) {{"
    );
    if let Some(statement) = native.registration() {
        let _ = writeln!(code, "        {statement}");
    }
    if modules.host {
        code.push_str("        native::register(registry);\n");
    }
    for view in &modules.views {
        let module = crate::ui::vm::script::module_name(view).to_ascii_lowercase();
        let _ = writeln!(code, "        {module}::register(registry);");
    }
    code.push_str("    }\n}\n\nyog_api::export_mod!(ScriptMod);\n");
    code
}

#[cfg(test)]
#[path = "script_lib_tests.rs"]
mod tests;

const HEADER: Header = Header {
    tool: "`yog build`",
    source: "yog.toml",
    regenerate: Regenerate::EveryBuild,
};
