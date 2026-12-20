//! Standard LSP over stdio for Yog Script.

pub(super) const WORDS: &[&str] = &["lsp"];

pub(super) fn run(_rest: &[String]) -> Result<(), String> {
    yog_cli::lsp::run().map_err(|error| error.to_string())
}
