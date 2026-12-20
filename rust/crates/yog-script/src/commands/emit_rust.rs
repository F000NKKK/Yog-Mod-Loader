//! `yog-script emit-rust <file.ys>`: standalone numeric lowering to stdout.

use std::{io::Write, path::Path};

pub(super) const WORDS: &[&str] = &["emit-rust"];
const USAGE: &str = "usage: yog-script emit-rust <file.ys>";

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    let [path] = rest else {
        return Err(USAGE.into());
    };
    if yog_ids::Format::of_path(Path::new(path)) != Some(yog_ids::Format::Script) {
        return Err(USAGE.into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let result = yog_script_build::native::lower(path, &text).map_err(|errors| {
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
