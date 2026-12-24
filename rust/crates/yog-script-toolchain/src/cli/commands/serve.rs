//! `yog serve`: the CLI as a service for the IDE (`crate::serve`).

pub(super) const WORDS: &[&str] = &["serve"];

pub(super) fn run(_rest: &[String]) -> Result<(), String> {
    crate::serve::run()
}
