//! The designers' host process (`crate::design::host`).

pub(super) const WORDS: &[&str] = &[crate::design::host::COMMAND];

pub(super) fn run(_rest: &[String]) -> Result<(), String> {
    crate::design::host::serve();
    Ok(())
}
