//! Source discovery shared by JVM builds and editor snapshots.

use super::SOURCES;
use std::path::{Path, PathBuf};
use yog_ids::Format;

fn script_files(dir: &Path, format: Format) -> Vec<PathBuf> {
    yog_analysis::files::with_ext(dir, &[format.ext()])
}

/// The mod's `.ys` sources (name, text), those the build generates
/// (`obj/generated/**`: the content's ids, the resources) among them. A
/// `.yns` (nanites) isn't built for the JVM this way.
pub fn sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    let generated = script_files(&root.join(yog_ids::project::GENERATED), Format::Script);
    script_files(&root.join(SOURCES), Format::Script)
        .into_iter()
        .chain(generated)
        .map(|f| {
            let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            Ok((crate::shown_path(root, &f), text))
        })
        .collect()
}
