//! Prepare a native Cargo project for an editor, not a build or check.

use std::path::{Path, PathBuf};

use crate::project::manifest::{YogToml, project_root};
use crate::project::{bench, script_lib};
use crate::ui::yui;
use crate::{content, diagnostics, yres};

use super::prepare::{
    prepare_dependency_imports, publish_dependency_imports, read_meta, resolve_metadata,
    restore_lock, write_cargo_graph,
};
use super::steps::warn_all;

/// Generate the analysis graph and the actual generated bindings. An
/// incomplete resource, screen or script must not prevent opening the Rust
/// project. The normal build/check path still validates every source.
pub(crate) fn prepare() -> Result<PathBuf, String> {
    super::targets::require_profile_toolchain()?;
    let root = project_root()?;
    let mut meta = read_meta(&root)?;
    meta.pin_api_for_editor(&root);
    let (refs, generated) = resources(&root, &mut meta);
    let benches = benchmarks(&root);
    // Guarantee a crate root even for a newly-created Script-only project,
    // before best-effort content generation.
    let mut imports = Vec::new();
    let native =
        match crate::script::targets::TargetPlan::read(&root, &meta).and_then(|mut targets| {
            imports = prepare_dependency_imports(&root, &meta, &mut targets)?;
            crate::script::native::generate_with_declarations(&root, &meta, &targets, &generated)
        }) {
            Ok(native) => native,
            Err(error) => {
                partial("native script binding", error);
                crate::script::native::NativeUnit::Absent
            }
        };
    script_lib::write(&root, root.join(content::GENERATED_FILE).is_file(), native)?;
    let build_dir = write_cargo_graph(&root, &meta, &benches, native)?;
    restore_lock(&root, &build_dir)?;
    if let Err(error) = publish_dependency_imports(&root, &build_dir, &meta, imports, false) {
        partial("Rust export contracts", error);
    }
    generate_content(&root, &meta, &refs);
    generate_screens(&root, &refs);
    if let Err(error) =
        script_lib::write(&root, root.join(content::GENERATED_FILE).is_file(), native)
    {
        partial("script root", error);
    }
    Ok(build_dir.join("Cargo.toml"))
}

fn partial(phase: &str, error: impl std::fmt::Display) {
    eprintln!("warning: IDE {phase}: {error}");
}

fn resources(
    root: &Path,
    meta: &mut YogToml,
) -> (yres::Refs, std::collections::BTreeMap<String, String>) {
    match yres::compile(root, &meta.id) {
        Ok(resources) => {
            warn_all(&resources.warnings);
            if let Err(error) = yres::write_sources(root, &resources) {
                partial("resource bindings", error);
            }
            if let Err(error) = resolve_metadata(meta, &resources.refs) {
                partial("manifest resources", error);
            }
            let generated = resources
                .script_source()
                .map(|source| (yres::GENERATED_SCRIPT.to_owned(), source))
                .into_iter()
                .collect();
            (resources.refs, generated)
        }
        Err(error) => {
            partial("resource bindings", error);
            (yres::Refs::default(), Default::default())
        }
    }
}

fn benchmarks(root: &Path) -> Vec<bench::BenchFile> {
    let benches = match bench::discover(root) {
        Ok(benches) => benches,
        Err(error) => {
            partial("benchmark discovery", diagnostics::reported(error));
            return Vec::new();
        }
    };
    if let Err(error) = bench::write_sources(root, &benches) {
        partial("benchmark bindings", error);
        return Vec::new();
    }
    benches
}

fn generate_content(root: &Path, meta: &YogToml, refs: &yres::Refs) {
    match content::compile(root, &meta.id, refs) {
        Ok(content) => {
            warn_all(&content.warnings);
            if let Err(error) = content::write_source(root, &content) {
                partial("content bindings", error);
            }
        }
        Err(error) => partial("content bindings", error),
    }
}

fn generate_screens(root: &Path, refs: &yres::Refs) {
    yui::set_resource_refs(refs);
    for diagnostic in yui::generate_editor(root) {
        if diagnostic.is_error() {
            partial("screen binding", diagnostics::reported(diagnostic));
        } else {
            warn_all(&[diagnostic]);
        }
    }
}
