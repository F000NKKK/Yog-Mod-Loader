//! Yog toolchain coordinator.
fn main() {
    yog_script_toolchain::run_cli(env!("CARGO_PKG_VERSION"));
}
