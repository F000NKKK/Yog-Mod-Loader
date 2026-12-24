//! Source discovery shared by JVM builds and editor snapshots.

use super::SOURCES;
use std::path::{Path, PathBuf};
use yog_ids::Format;

fn script_files(dir: &Path, format: Format) -> Vec<PathBuf> {
    yog_analysis::files::with_ext(dir, &[format.ext()])
}

/// Authored `.ys` files, read once for a build's source snapshot.
pub fn authored_sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    read_sources(root, &root.join(SOURCES))
}

/// The `.ys` bindings written by the build's content and UI generators.
pub fn generated_sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    read_sources(root, &root.join(yog_ids::project::GENERATED))
}

/// All `.ys` sources for project-wide editor analysis. Nanites are separate.
pub fn sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut sources = authored_sources(root)?;
    sources.extend(generated_sources(root)?);
    Ok(sources)
}

fn read_sources(root: &Path, dir: &Path) -> Result<Vec<(String, String)>, String> {
    script_files(dir, Format::Script)
        .into_iter()
        .map(|f| {
            let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            Ok((crate::shown_path(root, &f), text))
        })
        .collect()
}
