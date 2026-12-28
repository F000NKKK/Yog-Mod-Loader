//! Authoritative generated inputs, outside authored and binding discovery.
//! The same files are opened read-only by the editor and compiled by the SDK.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub(super) enum Backend {
    Rust,
    RustMap,
    RustImports,
    Java,
}

impl Backend {
    fn directory(self) -> &'static str {
        match self {
            Self::Rust | Self::RustMap => yog_ids::script_target::RUST,
            Self::RustImports => yog_ids::script_manifest::IMPORTS,
            Self::Java => yog_ids::script_target::JVM,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Rust => "g.rs",
            Self::RustMap => "g.rs.map.json",
            Self::RustImports => "g.ys",
            Self::Java => "g.java",
        }
    }

    fn relative_path(self, source: &str) -> Result<PathBuf, String> {
        if source.contains(['\\', ':'])
            || source
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
            || !source.ends_with(".ys")
        {
            return Err(format!("invalid generated source path: {source:?}"));
        }
        Ok(Path::new(source).with_extension(self.extension()))
    }
}

/// Stable compiler input path under the generated directory.
pub(super) fn relative_input(backend: Backend, source: &str) -> Result<PathBuf, String> {
    Ok(Path::new(yog_ids::project::SCRIPT_GENERATED)
        .join(backend.directory())
        .join(backend.relative_path(source)?))
}

pub(super) fn published_input(
    root: &Path,
    backend: Backend,
    source: &str,
) -> Result<PathBuf, String> {
    let relative = relative_input(backend, source)?;
    verify_ancestors(
        root,
        relative.parent().expect("generated path has a parent"),
    )?;
    let path = root.join(relative);
    verify_file(&path)?;
    Ok(path)
}

/// Write actual emitted bytes, preserving identical file timestamps.
/// Prune only this backend's stale generated files after successful lowering.
pub(super) fn publish<'a>(
    root: &Path,
    backend: Backend,
    sources: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<(), String> {
    let relative = Path::new(yog_ids::project::SCRIPT_GENERATED).join(backend.directory());
    let mut wanted = BTreeMap::new();
    for (name, code) in sources {
        let path = backend.relative_path(name)?;
        if wanted.insert(path.clone(), code).is_some() {
            return Err(format!("duplicate generated path: {}", path.display()));
        }
    }
    let directory = root.join(&relative);
    let mut previous = Vec::new();
    // Verify every ancestor before inspecting or writing. Refuse symlinks,
    // including stale ones: no cleanup can escape this reserved directory.
    verify_ancestors(root, &relative)?;
    collect(&directory, backend.extension(), &mut previous)?;
    for (path, code) in &wanted {
        let path = relative.join(path);
        verify_ancestors(root, path.parent().expect("generated path has a parent"))?;
        let file = root.join(&path);
        verify_file(&file)?;
        crate::write_if_changed(&file, code)?;
    }
    for file in previous {
        let rel = file.strip_prefix(&directory).expect("collected child");
        if !wanted.contains_key(rel) {
            fs::remove_file(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        }
    }
    Ok(())
}

pub(super) fn verify_ancestors(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for part in relative.components() {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.is_dir() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(format!("not a generated directory: {}", current.display())),
        }
    }
    Ok(())
}

pub(super) fn verify_file(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(format!("not a generated file: {}", path.display())),
    }
}

fn collect(dir: &Path, extension: &str, paths: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("{}: {error}", dir.display())),
    };
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if kind.is_symlink() {
            return Err(format!(
                "symlink in generated directory: {}",
                path.display()
            ));
        }
        if kind.is_dir() {
            collect(&path, extension, paths)?;
        } else if kind.is_file() && path.to_string_lossy().ends_with(&format!(".{extension}")) {
            paths.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "artifacts_tests.rs"]
mod tests;
