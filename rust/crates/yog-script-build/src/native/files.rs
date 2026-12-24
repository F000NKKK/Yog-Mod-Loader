//! Read a standalone native compilation unit for the CLI and script tool.
use super::{NativeSource, RustSource, lower_project};
use std::path::Path;

/// Read and lower authored .ys files as one project. No output is published
/// until every file has been read and the entire unit has checked.
pub fn lower_paths(paths: &[String]) -> Result<RustSource, String> {
    if paths.is_empty()
        || paths
            .iter()
            .any(|path| yog_ids::Format::of_path(Path::new(path)) != Some(yog_ids::Format::Script))
    {
        return Err("native generation requires one or more .ys files".into());
    }
    let texts = paths
        .iter()
        .map(|path| std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let sources = paths
        .iter()
        .zip(&texts)
        .map(|(name, text)| NativeSource { name, text })
        .collect::<Vec<_>>();
    lower_project(&sources).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    })
}
