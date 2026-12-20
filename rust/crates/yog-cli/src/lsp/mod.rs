//! Standard Language Server Protocol adapter for the Yog Script analyzer.

mod completion;
mod diagnostics;
mod document;
mod semantic;
mod server;

pub use server::run;
