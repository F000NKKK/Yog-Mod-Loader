//! Exercise the real registration path with independent dynamic libraries.
use super::SERIAL;
use crate::globals::{API_TABLE, CURRENT_REGISTRATION};
use crate::mods::loading::{AbiVersionFn, invoke_mod_register};
use std::path::PathBuf;
use std::process::Command;
use substrate_lock::Locked;
use yog_hot_reload::{GenerationAllocator, LoadedModule};

fn build_fixture(tag: &str, cfg: Option<&str>) -> (PathBuf, PathBuf) {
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
    (library, marker)
}

fn fixture(tag: &str, cfg: Option<&str>) -> (LoadedModule, PathBuf) {
    let (library, marker) = build_fixture(tag, cfg);
    let module =
        unsafe { LoadedModule::load(&library, GenerationAllocator::new().next()) }.unwrap();
    let abi = module
        .with_library(|library| unsafe {
            library.get::<AbiVersionFn>(b"yog_abi_version").unwrap()()
        })
        .unwrap();
    assert_eq!(abi, if cfg == Some("legacy") { 60000 } else { 60001 });
    assert!(yog_abi::compatible(abi));
    (module, marker)
}

#[test]
fn runtime_invokes_generation_teardown_after_purge() {
    let _serial = SERIAL.locked();
    let (module, marker) = fixture("normal", None);
    invoke_mod_register(&module, &API_TABLE, marker.to_str().unwrap()).unwrap();
    assert!(CURRENT_REGISTRATION.with(|current| current.borrow().is_none()));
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

#[test]
fn checked_registration_rejection_purges_real_handlers_and_allows_retry() {
    use crate::bus::ROUTER;
    use crate::mods::{handlers::hot_reloader, loading::load_mod_lib};
    use yog_abi::{YogReply, status};
    let _serial = SERIAL.locked();
    let (rejected, marker) = build_fixture("checked-reject", Some("reject"));
    let id = marker.to_str().unwrap();
    let address = ROUTER.resolve("fixture:checked/service");
    let event = ROUTER.resolve("fixture:checked/event");
    assert!(load_mod_lib(&rejected, &API_TABLE, id).is_none());
    assert!(CURRENT_REGISTRATION.with(|current| current.borrow().is_none()));
    assert!(hot_reloader().active(id).is_none());
    assert!(!ROUTER.provided(address));
    assert!(!ROUTER.heard(event));
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "checked\nteardown-after-purge\n"
    );

    let (accepted, _) = build_fixture("checked-accept", Some("checked"));
    let module = load_mod_lib(&accepted, &API_TABLE, id).unwrap();
    assert!(ROUTER.provided(address));
    assert!(ROUTER.heard(event));
    assert_eq!(
        ROUTER.call(address, &[], &YogReply::discard(), |_, _, _| panic!(
            "not Java"
        )),
        status::OK
    );
    assert!(hot_reloader().reject(id, &module));
    assert!(!module.is_loaded());
    assert!(!ROUTER.provided(address));
    assert!(!ROUTER.heard(event));
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "checked\nteardown-after-purge\nchecked\nteardown-after-purge\n"
    );
}

#[test]
fn checked_registration_without_teardown_is_never_invoked() {
    use crate::mods::{handlers::hot_reloader, loading::load_mod_lib};
    let _serial = SERIAL.locked();
    let (library, marker) = build_fixture("checked-no-teardown", Some("no_teardown"));
    let id = marker.to_str().unwrap();
    assert!(load_mod_lib(&library, &API_TABLE, id).is_none());
    assert!(!marker.exists());
    assert!(hot_reloader().active(id).is_none());
}

#[cfg(feature = "dev")]
#[test]
fn hot_reload_rejection_does_not_leave_a_failed_active_generation() {
    use crate::bus::ROUTER;
    use crate::mods::{
        handlers::hot_reloader, hot_reload::trigger_hot_reload, loading::load_mod_lib,
    };
    use std::io::Write;
    let _serial = SERIAL.locked();
    let (initial, marker) = build_fixture("reload-initial", Some("checked"));
    let id = marker.to_str().unwrap();
    let old = load_mod_lib(&initial, &API_TABLE, id).unwrap();
    let (rejected, _) = build_fixture("reload-reject", Some("reject"));
    let archive = rejected.with_extension("yog");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    zip.start_file(
        format!(
            "{}/{}/fixture.{}",
            yog_ids::archive::NATIVES,
            yog_ids::platform::host_tag(),
            std::env::consts::DLL_EXTENSION
        ),
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(&std::fs::read(rejected).unwrap()).unwrap();
    zip.finish().unwrap();
    assert!(!trigger_hot_reload(id, &archive));
    assert!(!old.is_loaded());
    assert!(hot_reloader().active(id).is_none());
    assert!(!ROUTER.provided(ROUTER.resolve("fixture:checked/service")));
    assert!(!ROUTER.heard(ROUTER.resolve("fixture:checked/event")));
    assert_eq!(
        std::fs::read_to_string(marker).unwrap(),
        "checked\nteardown-after-purge\nchecked\nteardown-after-purge\n"
    );
}
