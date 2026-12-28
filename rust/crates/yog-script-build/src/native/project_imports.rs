//! Shared project-level Rust import discovery for the build and editor.
use std::{collections::BTreeMap, fs, io, path::Path};

use yog_codegen_ys::interop::decode_import_metadata;
use yog_data::Diagnostic;
use yog_formats::manifest::{ManifestFile, ScriptImport};

use super::{
    NativeImportPlan, NativeSource, RustSource,
    project::{import_declarations, lower_project_inner},
};

/// A verified immutable snapshot of the native import selections.
#[derive(Default)]
pub struct ProjectImports {
    plans: Vec<NativeImportPlan>,
}

impl ProjectImports {
    pub fn read(root: &Path, settings: &[ScriptImport]) -> Result<Self, String> {
        let mut plans = Vec::new();
        if settings.is_empty() {
            return Ok(Self::default());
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
        import_declarations(&plans)?;
        Ok(Self { plans })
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
        Self::read(
            root,
            manifest
                .value
                .script
                .as_ref()
                .map_or(&[], |script| script.imports.as_slice()),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.plans.is_empty()
    }

    pub fn declarations(&self) -> BTreeMap<&str, &str> {
        // The selections were validated as one unit by read().
        import_declarations(&self.plans).expect("verified project import declarations")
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
        lower_project_inner(files, None, &self.plans)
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
