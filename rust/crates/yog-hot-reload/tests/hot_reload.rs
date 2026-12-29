use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use substrate_lock::Locked;

use yog_hot_reload::{
    GenerationAllocator, HotReloader, LoadedModule, ModuleGeneration, ModuleRegistry,
};

fn cdylib_ext() -> &'static str {
    if cfg!(target_os = "windows") {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

/// Compiles the fixture into its own distinct output file each call, so
/// "old" and "new" generations are genuinely separate `dlopen`s rather than
/// the same path reloaded (which some dynamic linkers just refcount).
fn build_fixture(tag: &str) -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest_dir.join("tests/fixtures/fixture.rs");
    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let out = out_dir.join(format!("libyog_hot_reload_fixture_{tag}.{}", cdylib_ext()));

    let status = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()))
        .args(["--crate-type=cdylib", "-o"])
        .arg(&out)
        .arg(&src)
        .status()
        .expect("failed to invoke rustc for fixture build");
    assert!(status.success(), "rustc failed to build the fixture cdylib");
    out
}

#[derive(Default)]
struct RecordingRegistry {
    retargets: Mutex<Vec<(String, ModuleGeneration, ModuleGeneration)>>,
    purges: Mutex<Vec<ModuleGeneration>>,
}

impl ModuleRegistry for RecordingRegistry {
    fn retarget(&self, mod_id: &str, from: ModuleGeneration, to: ModuleGeneration) {
        self.retargets.locked().push((mod_id.to_string(), from, to));
    }

    fn purge(&self, generation: ModuleGeneration) {
        self.purges.locked().push(generation);
    }
}

#[test]
fn defers_hard_unload_until_in_flight_call_completes() {
    let v1 = build_fixture("v1");
    let v2 = build_fixture("v2");

    let reloader = HotReloader::new(RecordingRegistry::default());
    let old_module = unsafe { reloader.load_initial("test-mod", &v1) }.expect("loading v1");
    let old_generation = old_module.generation();

    // Simulate a call still executing inside the old module while reload happens.
    let guard = old_module
        .enter()
        .expect("old module should still be loaded");

    let new_module = unsafe { reloader.reload("test-mod", &v2) }.expect("reloading to v2");
    let new_generation = new_module.generation();

    assert_eq!(
        reloader.active("test-mod").unwrap().generation(),
        new_generation
    );
    assert_eq!(
        reloader.registry_retargets(),
        vec![("test-mod".to_string(), old_generation, new_generation)]
    );
    assert!(
        old_module.is_loaded(),
        "old module must stay loaded while a call is in flight"
    );
    assert!(
        reloader.registry_purges().is_empty(),
        "purge must not run before it's safe to unload"
    );

    drop(guard);

    assert!(
        !old_module.is_loaded(),
        "old module should hard-unload once the in-flight call finishes"
    );
    assert_eq!(reloader.registry_purges(), vec![old_generation]);
}

#[test]
fn hard_unloads_immediately_when_nothing_is_in_flight() {
    let v1 = build_fixture("v1-immediate");
    let v2 = build_fixture("v2-immediate");

    let reloader = HotReloader::new(RecordingRegistry::default());
    let old_module = unsafe { reloader.load_initial("immediate-mod", &v1) }.expect("loading v1");
    let old_generation = old_module.generation();

    unsafe { reloader.reload("immediate-mod", &v2) }.expect("reloading to v2");

    assert!(
        !old_module.is_loaded(),
        "with nothing in flight, unload should happen right away"
    );
    assert_eq!(reloader.registry_purges(), vec![old_generation]);
}

#[test]
fn teardown_runs_once_after_purge_with_the_actual_library_mapped() {
    let path = build_fixture("teardown");
    let module = unsafe { LoadedModule::load(&path, GenerationAllocator::new().next()) }.unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    let retired = module.clone();
    assert!(module.set_teardown(move |library| {
        // The library is no longer available to new callers, but its own
        // shutdown entry point is callable through this exclusive owner.
        assert!(retired.enter().is_none());
        assert!(retired.with_library(|_| ()).is_none());
        assert!(!retired.is_loaded());
        let close = unsafe {
            library
                .get::<unsafe extern "C" fn() -> usize>(b"fixture_close")
                .unwrap()
        };
        assert_eq!(unsafe { close() }, 1);
        observed.locked().push("teardown");
        true
    }));
    assert!(!module.set_teardown(|_| panic!("duplicate teardown")));
    let in_flight = module.enter().unwrap();
    let purged = calls.clone();
    module.retire(move || purged.locked().push("purge"));
    module.retire(|| panic!("must not replace the first purge"));
    assert!(module.is_loaded());
    assert!(module.enter().is_none());
    assert!(module.with_library(|_| ()).is_none());
    assert!(calls.locked().is_empty());
    drop(in_flight);
    assert_eq!(*calls.locked(), ["purge", "teardown"]);
    assert!(!module.is_loaded());
    assert!(!module.is_pinned());
    assert!(!module.set_teardown(|_| false));
}

#[test]
fn retirement_from_a_symbol_callback_completes_after_it_returns() {
    let path = build_fixture("reentrant-retire");
    let module = unsafe { LoadedModule::load(&path, GenerationAllocator::new().next()) }.unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    assert!(module.set_teardown(move |_| {
        observed.locked().push("teardown");
        true
    }));
    module
        .with_library(|library| {
            let purged = calls.clone();
            module.retire(move || purged.locked().push("purge"));
            assert!(module.enter().is_none());
            let version = unsafe {
                library
                    .get::<unsafe extern "C" fn() -> i64>(b"fixture_version")
                    .unwrap()
            };
            assert_eq!(unsafe { version() }, 1);
            assert!(calls.locked().is_empty());
            calls.locked().push("returned");
        })
        .unwrap();
    assert_eq!(*calls.locked(), ["returned", "purge", "teardown"]);
    assert!(!module.is_loaded());
    assert!(!module.is_pinned());
}

#[test]
fn failed_teardown_pins_retired_code_without_admitting_calls() {
    let path = build_fixture("failed-teardown");
    let module = unsafe { LoadedModule::load(&path, GenerationAllocator::new().next()) }.unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    assert!(module.set_teardown(move |_| {
        observed.locked().push("teardown failed");
        false
    }));
    let purged = calls.clone();
    module.retire(move || purged.locked().push("purge"));
    assert_eq!(*calls.locked(), ["purge", "teardown failed"]);
    assert!(!module.is_loaded());
    assert!(module.is_pinned());
    assert!(module.enter().is_none());
    assert!(module.with_library(|_| ()).is_none());
}

#[test]
fn panicking_purge_never_executes_teardown_or_unmaps_code() {
    let path = build_fixture("panicking-purge");
    let module = unsafe { LoadedModule::load(&path, GenerationAllocator::new().next()) }.unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    assert!(module.set_teardown(move |_| {
        observed.locked().push("teardown");
        true
    }));
    module.retire(|| panic!("host purge failed"));
    assert!(calls.locked().is_empty());
    assert!(module.is_pinned());
    assert!(!module.is_loaded());
    assert!(module.enter().is_none());
}

// Small accessors so the test can inspect the fake registry through the
// `HotReloader` without `HotReloader` itself needing to expose its
// internals for production use.
trait TestRegistryAccess {
    fn registry_retargets(&self) -> Vec<(String, ModuleGeneration, ModuleGeneration)>;
    fn registry_purges(&self) -> Vec<ModuleGeneration>;
}

impl TestRegistryAccess for HotReloader<RecordingRegistry> {
    fn registry_retargets(&self) -> Vec<(String, ModuleGeneration, ModuleGeneration)> {
        self.registry().retargets.locked().clone()
    }

    fn registry_purges(&self) -> Vec<ModuleGeneration> {
        self.registry().purges.locked().clone()
    }
}

#[test]
fn rejected_generation_is_purged_without_removing_a_replacement() {
    let v1 = build_fixture("reject-v1");
    let v2 = build_fixture("reject-v2");
    let reloader = HotReloader::new(RecordingRegistry::default());
    let old = unsafe { reloader.load_initial("mod", &v1) }.unwrap();
    let guard = old.enter().unwrap();
    let replacement = unsafe { reloader.reload("mod", &v2) }.unwrap();
    assert!(!reloader.reject("mod", &old));
    assert_eq!(
        reloader.active("mod").unwrap().generation(),
        replacement.generation()
    );
    assert!(reloader.reject("mod", &replacement));
    assert!(!reloader.reject("mod", &replacement));
    assert!(reloader.all_active().is_empty());
    assert_eq!(reloader.registry_purges(), vec![replacement.generation()]);
    drop(guard);
    assert_eq!(
        reloader.registry_purges(),
        vec![replacement.generation(), old.generation()]
    );
}
