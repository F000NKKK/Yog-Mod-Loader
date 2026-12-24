//! Standalone and supervised Yog Script compiler.
fn main() {
    yog_script_toolchain::run_compiler(env!("CARGO_PKG_VERSION"));
}
