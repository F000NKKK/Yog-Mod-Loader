//! Language intelligence is shipped as a separate executable.
use std::process::Command;

#[test]
fn cli_does_not_dispatch_lsp() {
    let output = Command::new(env!("CARGO_BIN_EXE_yog"))
        .arg("lsp")
        .output()
        .expect("run yog");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown command: lsp"));
}
