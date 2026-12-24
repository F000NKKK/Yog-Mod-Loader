//! `yog doctor`: what the machine has of what building a mod needs.

pub(super) const WORDS: &[&str] = &["doctor"];

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    match rest {
        [] => crate::cli::project::setup::doctor_cmd(false),
        [flag] if flag == "--json" => crate::cli::project::setup::doctor_cmd(true),
        _ => Err("usage: yog doctor [--json]".into()),
    }
}
