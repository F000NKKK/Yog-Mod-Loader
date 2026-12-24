//! A mod's project: `yog.toml`, the generated `Cargo.toml` and Rust names,
//! its `#[yog_export]` crate, its benchmarks.

pub mod bench;
pub mod cargo_toml;
pub(crate) mod dispatch;
pub mod exports;
pub mod manifest;
pub(crate) mod rust_code;
pub mod script_lib;
pub(crate) mod sdk;
pub mod toml;
