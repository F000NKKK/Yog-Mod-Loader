//! Yog Script language server and project-aware analysis. The standalone
//! executable owns the LSP transport; build tools can use the project utilities.

#![warn(missing_docs)]

#[cfg(feature = "lsp")]
pub mod lsp;
pub mod script;

/// The project's relative path, using `/` separators on every platform.
pub(crate) fn shown_path(root: &std::path::Path, path: &std::path::Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', yog_ids::sep::PATH)
}
