//! Standard Language Server Protocol adapter for the Yog Script analyzer.

mod call_hierarchy;
mod code_action;
mod completion;
mod diagnostics;
mod document;
mod formatting;
mod inlay;
mod outline;
mod rename;
mod semantic;
mod server;
mod signature;
mod type_hierarchy;
mod uri;
mod workspace;

pub use server::{listen, listen_with_health, run};
