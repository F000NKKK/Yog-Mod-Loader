//! `yog ui gen [file.yui ...]`: screens' code generated (no files: every
//! `src/**/*.yui`).

pub(super) const WORDS: &[&str] = &["ui"];
const GEN: &str = "gen";
const USAGE: &str = "usage: yog ui gen [file.yui ... | --editor]  (no files: every src/**/*.yui)";

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    match rest.first().map(String::as_str) {
        Some(GEN) if rest.get(1).is_some_and(|arg| arg == "--editor") => {
            if rest.len() != 2 {
                return Err(USAGE.into());
            }
            crate::cli::pipeline::steps::ui_gen_editor()
        }
        Some(GEN) => crate::cli::pipeline::steps::ui_gen(rest.get(1..).unwrap_or_default()),
        _ => Err(USAGE.into()),
    }
}
