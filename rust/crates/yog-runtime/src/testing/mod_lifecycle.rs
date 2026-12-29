//! Exercise the real registration path with independent dynamic libraries.
use super::SERIAL;
use crate::globals::{API_TABLE, CURRENT_REGISTRATION};
use crate::mods::loading::{AbiVersionFn, invoke_mod_register};
use std::path::PathBuf;
use std::process::Command;
use substrate_lock::Locked;
use yog_hot_reload::{GenerationAllocator, LoadedModule};

fn fixture(tag: &str, cfg: Option<&str>) -> (LoadedModule, PathBuf) {
    let root =
        std::env::temp_dir().join(format!("yog-native-lifecycle-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let marker = root.join("calls.txt");
    if marker.exists() {
        std::fs::remove_file(&marker).unwrap();
    }
    let library = root.join(format!("fixture.{}", std::env::consts::DLL_EXTENSION));
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/testing/fixtures/mod_lifecycle.rs");
    let mut command = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()));
    command.args(["--edition=2024", "--crate-type=cdylib"]);
    if let Some(cfg) = cfg {
        command.args(["--cfg", cfg]);
    }
    assert!(
        command
            .arg(source)
            .arg("-o")
            .arg(&library)
            .status()
            .unwrap()
            .success()
    );
    let module =
        unsafe { LoadedModule::load(&library, GenerationAllocator::new().next()) }.unwrap();
    let abi = module
        .with_library(|library| unsafe {
            library.get::<AbiVersionFn>(b"yog_abi_version").unwrap()()
        })
        .unwrap();
    assert_eq!(
        abi,
        if cfg == Some("legacy") {
            60000
        } else {
            yog_abi::ABI_VERSION
        }
    );
    assert!(yog_abi::compatible(abi));
    (module, marker)
}

#[test]
fn runtime_invokes_generation_teardown_after_purge() {
    let _serial = SERIAL.locked();
    let (module, marker) = fixture("normal", None);
    invoke_mod_register(&module, &API_TABLE, marker.to_str().unwrap()).unwrap();
    assert!(CURRENT_REGISTRATION.locked().is_none());
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "register\n");

    let guard = module.enter().unwrap();
    let purge_marker = marker.clone();
    module.retire(move || {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(purge_marker)
            .unwrap();
        writeln!(file, "purge").unwrap();
    });
    assert!(module.enter().is_none());
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "register\n");
    drop(guard);
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "register\npurge\nteardown\n"
    );
    assert!(!module.is_loaded());
    assert!(!module.is_pinned());
    module.retire(|| panic!("duplicate purge"));
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "register\npurge\nteardown\n"
    );
}

#[test]
fn runtime_accepts_legacy_native_mod_without_teardown() {
    let _serial = SERIAL.locked();
    let (module, marker) = fixture("legacy", Some("legacy"));
    invoke_mod_register(&module, &API_TABLE, marker.to_str().unwrap()).unwrap();
    module.retire(|| {});
    assert_eq!(std::fs::read_to_string(marker).unwrap(), "register\n");
    assert!(!module.is_loaded());
    assert!(!module.is_pinned());
}

#[test]
fn runtime_keeps_failed_teardown_mapped_and_inaccessible() {
    let _serial = SERIAL.locked();
    let (module, marker) = fixture("failure", Some("fail_teardown"));
    invoke_mod_register(&module, &API_TABLE, marker.to_str().unwrap()).unwrap();
    module.retire(|| {});
    assert_eq!(
        std::fs::read_to_string(marker).unwrap(),
        "register\nteardown\n"
    );
    assert!(module.is_pinned());
    assert!(module.enter().is_none());
    assert!(module.with_library(|_| ()).is_none());
}
