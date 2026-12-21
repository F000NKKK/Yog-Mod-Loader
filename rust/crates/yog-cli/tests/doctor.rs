#[cfg(unix)]
#[test]
fn doctor_reports_exact_installed_toolchain_without_changing_default() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let temp = std::env::temp_dir().join(format!("yog-doctor-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let rustup = temp.join("rustup");
    std::fs::write(
        &rustup,
        r#"#!/bin/sh
case "$*" in
  'run 1.100.0 rustc --version') echo 'rustc 1.100.0 (fake)' ;;
  'run 1.100.0 cargo --version') echo 'cargo 1.100.0 (fake)' ;;
  'run 1.100.0 cargo zigbuild --help') echo help ;;
  '--version') echo 'rustup 1.30.0' ;;
  'target list --installed --toolchain 1.100.0') echo x86_64-unknown-linux-gnu ;;
  *) exit 20 ;;
esac
"#,
    )
    .unwrap();
    std::fs::set_permissions(&rustup, std::fs::Permissions::from_mode(0o755)).unwrap();
    let report = Command::new(env!("CARGO_BIN_EXE_yog"))
        .args(["doctor", "--json"])
        .env("PATH", &temp)
        .output()
        .unwrap();
    assert!(report.status.success(), "{:?}", report);
    let json: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(json["rust_toolchain"], "1.100.0");
    assert_eq!(json["rustc"], "rustc 1.100.0 (fake)");
    assert_eq!(json["cargo"], "cargo 1.100.0 (fake)");
    assert_eq!(json["cargo_zigbuild"], true);
    std::fs::remove_dir_all(&temp).unwrap();
}
