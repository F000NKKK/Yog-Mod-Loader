//! Standard Language Server Protocol adapter for the Yog Script analyzer.

mod completion;
mod diagnostics;
mod document;
mod inlay;
mod outline;
mod semantic;
mod server;
mod signature;
mod uri;

pub use server::run;
