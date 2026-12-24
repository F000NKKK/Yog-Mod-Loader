//! Shared Yog toolchain operations: `yog.toml` parsing, the generated
//! `obj/` workspace, `.yres` resources, `content/` blocks and items,
//! `.yui` screens and `#[yog_export]` crates.
//!
//! The coordinator and both independent workers share the same project engine.
//! This is an internal toolchain crate, not the mod-facing API.

// What the binary, tests and benches reach is documented (the rest is `pub(crate)`).
#![warn(missing_docs)]

mod cli;
mod consts;
pub mod content;
pub mod design;
pub mod diagnostics;
pub mod files;
mod frontend;
pub mod media;
pub mod project;
pub mod script;
pub mod serve;
mod service;
pub mod ui;
pub mod yres;

/// `path` with `/` between its parts, whatever the system's separator.
pub fn slash_path(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', yog_ids::sep::PATH)
}

/// `path` as a project shows it: relative to its `root`, `/`-separated.
pub(crate) fn shown_path(root: &std::path::Path, path: &std::path::Path) -> String {
    slash_path(path.strip_prefix(root).unwrap_or(path))
}

/// Writes generated `code` to `path` unless it's already there
/// ([`yog_codegen::write_if_changed`]), the error naming the file.
pub(crate) fn write_if_changed(
    path: &std::path::Path,
    code: impl AsRef<[u8]>,
) -> Result<(), String> {
    yog_codegen::write_if_changed(path, code)
        .map(drop)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Run the coordinating CLI. The core and coordinator release line must match.
pub fn run_cli(version: &'static str) {
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION"),
        "toolchain core version mismatch"
    );
    frontend::main(frontend::Role::Coordinator, version);
}
/// Run the independently installed generator worker.
pub fn run_generator(version: &'static str) {
    frontend::main(frontend::Role::Generator, version);
}
/// Run the independently installed compiler worker.
pub fn run_compiler(version: &'static str) {
    frontend::main(frontend::Role::Compiler, version);
}
