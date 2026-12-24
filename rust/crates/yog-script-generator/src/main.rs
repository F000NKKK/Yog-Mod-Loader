//! Standalone and supervised Yog Script generator.
fn main() {
    yog_script_toolchain::run_generator(env!("CARGO_PKG_VERSION"));
}
