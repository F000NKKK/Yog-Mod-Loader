//! Generate the native Rust source, with no build or packaging side effects.
use std::io::Write;

pub(super) const WORDS: &[&str] = &["emit-native"];

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    let output = yog_script_build::native::lower_paths(rest)?;
    std::io::stdout()
        .lock()
        .write_all(output.code.as_bytes())
        .map_err(|e| e.to_string())
}
