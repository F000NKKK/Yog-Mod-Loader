//! `yog-script emit-rust <file.ys>...`: lower authored native sources to stdout.

use std::io::Write;

pub(super) const WORDS: &[&str] = &["emit-rust"];

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    let result = yog_script_build::native::lower_paths(rest)?;
    std::io::stdout()
        .lock()
        .write_all(result.code.as_bytes())
        .map_err(|e| e.to_string())
}
