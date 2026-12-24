//! `yog-script emit-rust <file.ys>...`: lower authored native sources to stdout.

use std::{io::Write, path::Path};
use yog_script_build::native::NativeSource;

pub(super) const WORDS: &[&str] = &["emit-rust"];
const USAGE: &str = "usage: yog-script emit-rust <file.ys>...";

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    if rest.is_empty()
        || rest
            .iter()
            .any(|path| yog_ids::Format::of_path(Path::new(path)) != Some(yog_ids::Format::Script))
    {
        return Err(USAGE.into());
    }
    let texts = rest
        .iter()
        .map(|path| std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let sources = rest
        .iter()
        .zip(&texts)
        .map(|(name, text)| NativeSource { name, text })
        .collect::<Vec<_>>();
    let result = yog_script_build::native::lower_project(&sources).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    std::io::stdout()
        .lock()
        .write_all(result.code.as_bytes())
        .map_err(|e| e.to_string())
}
