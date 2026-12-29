use super::*;
use crate::project::{cargo_toml::generate_cargo_toml, manifest::parse_yog_toml};
use crate::script::{
    native::{self, NativeUnit},
    targets::TargetPlan,
};
use crate::{content, yres};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("yog root проект-{}-{nonce}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        Self(root)
    }

    fn put(&self, path: &str, value: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }

    fn generated(&self, unit: NativeUnit) -> String {
        write(&self.0, false, unit).unwrap();
        fs::read_to_string(root_file(&self.0)).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn native_host_discovery_is_optional_and_respects_an_authored_root() {
    let f = Fixture::new();
    let pure = f.generated(NativeUnit::Absent);
    assert_eq!(lib_path(&f.0), "generated/mod.g.rs");
    assert!(pure.contains("fn register(_registry:"));
    assert!(!pure.contains("mod native;"));

    // A loose native.rs is not an implicit entry point. The directory
    // convention preserves normal Rust submodule resolution.
    f.put("src/native.rs", "// unrelated helper");
    assert_eq!(f.generated(NativeUnit::Absent), pure);

    f.put(
        "src/native/mod.rs",
        "pub(super) fn register(_: &mut yog_api::Registry) {}",
    );
    let directory = f.generated(NativeUnit::Registered);
    assert!(directory.contains("#[path = \"../../src/native/mod.rs\"]"));
    assert!(
        directory
            .find("yog_script_native::register(registry);")
            .unwrap()
            < directory
                .find("\n        native::register(registry);")
                .unwrap()
    );

    // Projects with their own Rust root own the whole graph. Never
    // overwrite or register their native module twice.
    f.put("src/lib.rs", "// authored root");
    assert_eq!(lib_path(&f.0), "../src/lib.rs");
    write(&f.0, false, NativeUnit::Registered).unwrap();
    assert_eq!(
        fs::read_to_string(f.0.join("src/lib.rs")).unwrap(),
        "// authored root"
    );
    assert_eq!(fs::read_to_string(root_file(&f.0)).unwrap(), directory);

    fs::remove_file(f.0.join("src/lib.rs")).unwrap();
    let linked = f.generated(NativeUnit::Linked);
    assert!(linked.contains("native::register(registry);"));
    assert!(!linked.contains("yog_script_native::register(registry);"));

    f.put("src/native/entrypoint.rs", "pub(super) fn register(_: &mut yog_api::Registry, _: impl FnMut(&mut yog_api::Registry)) {}");
    let owned = f.generated(NativeUnit::Registered);
    assert!(owned.contains("#[path = \"../../src/native/entrypoint.rs\"]"));
    assert!(owned.contains("native_entrypoint::register(registry,"));
    assert!(owned.contains("pub use native::*;"));
    assert!(!owned.contains("\n        native::register(registry);"));
    assert_eq!(
        owned
            .matches("yog_script_native::register(registry);")
            .count(),
        1
    );
    let no_script = f.generated(NativeUnit::Absent);
    assert!(!no_script.contains("yog_script_native::"));
    assert!(
        no_script.contains("native_entrypoint::register(registry, |_: &mut yog_api::Registry| {})")
    );
    fs::remove_file(f.0.join("src/native/entrypoint.rs")).unwrap();
    assert_eq!(f.generated(NativeUnit::Linked), linked);

    fs::remove_file(f.0.join("src/native/mod.rs")).unwrap();
    assert_eq!(f.generated(NativeUnit::Absent), pure);
}

#[test]
fn generated_root_links_native_host_with_actual_script_and_content() {
    let f = Fixture::new();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let config = format!(
        "[mod]\nid='mixedroot'\n[script]\ntarget='rust'\n[dev]\nyog_api_path={:?}\n[dependencies]\nyog-abi={{path={:?}}}\n",
        api.to_string_lossy(),
        abi.to_string_lossy()
    );
    f.put("yog.toml", &config);
    f.put("src/Kernel.ys", "public record Kernel(i32 Value);");
    f.put("src/Lifecycle.ys", "mod Lifecycle { Lifecycle() { Server.Tick += OnTick; } public static void OnTick(Server.TickArgs args) {} }");
    f.put(
        "src/native/mod.rs",
        "mod adapter; pub(super) use adapter::register; #[cfg(test)] mod probe;",
    );
    f.put(
        "src/native/adapter.rs",
        include_str!("script_lib_tests/adapter.rs.txt"),
    );
    let driver = format!(
        "{}\n{}",
        include_str!("../script/native_tests/event_probe_host.rs.txt"),
        include_str!("script_lib_tests/probe.rs.txt")
    );
    f.put("src/native/probe.rs", &driver);
    f.put("resources/Numbers.yres", r#"{ "limit": 23 }"#);
    f.put("content/ruby.yitem", r#"{ model: { parent: "generated", textures: { layer0: "@texture:minecraft:item/emerald" } } }"#);

    let meta = parse_yog_toml(&config).unwrap();
    let targets = TargetPlan::read(&f.0, &meta).unwrap();
    let resources = yres::compile(&f.0, &meta.id).unwrap();
    yres::write_sources(&f.0, &resources).unwrap();
    let built_content = content::compile(&f.0, &meta.id, &resources.refs).unwrap();
    content::write_source(&f.0, &built_content).unwrap();
    crate::script::check_project(&f.0, &built_content.ids, &targets).unwrap();
    let unit = native::generate(&f.0, &meta, &targets).unwrap();
    assert!(matches!(unit, NativeUnit::Registered));
    write(&f.0, built_content.source.is_some(), unit).unwrap();
    let root = fs::read_to_string(root_file(&f.0)).unwrap();
    assert!(root.contains("yog_api::resources!();"));
    assert!(root.contains("yog_api::content!();"));
    assert!(!f.0.join("src/lib.rs").exists());

    // Use the real generated Cargo graph and root directly, not a copied
    // or test-substituted entry point. The probe lives in the native module.
    let manifest = generate_cargo_toml(&meta, &[], &lib_path(&f.0), unit);
    f.put("obj/Cargo.toml", &manifest);
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        f.0.join("obj/Cargo.lock"),
    )
    .unwrap();
    run_probe(&f, "automatic");
    // In host-owned mode the native module is a module graph rather than
    // the implicit registration hook. A public API and crate-private
    // aliases survive without an authored lib.rs.
    f.put(
        "src/native/mod.rs",
        "pub mod vm; pub(crate) mod service; pub(crate) mod adapter; #[cfg(test)] mod probe;",
    );
    f.put(
        "src/native/vm.rs",
        "pub fn value() -> i64 { crate::service::OFFSET }",
    );
    f.put(
        "src/native/service.rs",
        "pub(crate) const OFFSET: i64 = 23;",
    );
    f.put(
        "src/native/entrypoint.rs",
        include_str!("script_lib_tests/entrypoint.rs.txt"),
    );
    write(&f.0, built_content.source.is_some(), unit).unwrap();
    for mode in ["owned", "omit", "duplicate"] {
        run_probe(&f, mode);
    }
}

fn run_probe(f: &Fixture, mode: &str) {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| f.0.join("target"))
        .join("mixed-generated-root");
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(f.0.join("obj"))
        .env("CARGO_TARGET_DIR", target)
        .env("YOG_ROOT_PROBE_MODE", mode)
        .args(["test", "--offline", "--quiet", "--lib", "--", "--nocapture"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}\n{}",
        mode,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("PASS mixed generated root"));
}

#[test]
fn rust_root_and_generated_script_share_the_sdk_scope() {
    let f = Fixture::new();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let config = format!(
        "[mod]\nid='sharedscope'\n[script]\ntarget='rust'\n[dev]\nyog_api_path={:?}\n[dependencies]\nyog-abi={{path={:?}}}\n",
        api.to_string_lossy(),
        abi.to_string_lossy()
    );
    f.put("yog.toml", &config);
    f.put(
        "src/ScopeReader.ys",
        r#"
using System.DependencyInjection;
public sealed class ScopeReader {
    public static void ConfigureServices(ref ContainerBuilder builder) {
        builder.Register<i64>(Lifetime.Singleton, () => new Shared<i64>(71i64));
    }
    public static i32 Read(in Scope scope) => scope.Resolve<i32>().Value;
    public static i64 ReadScriptService(in Scope scope) => scope.Resolve<i64>().Value;
}
"#,
    );
    f.put(
        "src/lib.rs",
        include_str!("script_lib_tests/scope-root.rs.txt"),
    );
    f.put(
        "src/probe.rs",
        &format!(
            "{}\n{}",
            include_str!("../script/native_tests/event_probe_host.rs.txt"),
            include_str!("script_lib_tests/scope-probe.rs.txt")
        ),
    );
    let meta = parse_yog_toml(&config).unwrap();
    let targets = TargetPlan::read(&f.0, &meta).unwrap();
    let resources = yres::compile(&f.0, &meta.id).unwrap();
    let built_content = content::compile(&f.0, &meta.id, &resources.refs).unwrap();
    crate::script::check_project(&f.0, &built_content.ids, &targets).unwrap();
    let unit = native::generate(&f.0, &meta, &targets).unwrap();
    assert!(matches!(unit, NativeUnit::Linked));
    assert_eq!(lib_path(&f.0), "../src/lib.rs");
    let manifest = generate_cargo_toml(&meta, &[], &lib_path(&f.0), unit);
    assert!(manifest.contains("yog-di = { path = "));
    f.put("obj/Cargo.toml", &manifest);
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        f.0.join("obj/Cargo.lock"),
    )
    .unwrap();
    run_probe(&f, "shared-scope");
}

#[test]
fn authored_entrypoint_is_discovered_and_uses_the_real_sdk() {
    let f = Fixture::new();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let config = format!(
        "[mod]\nid='authoredroot'\n[script.files]\n'src/lifecycle/Lifecycle.ys'='rust'\n'src/Hooks.ys'='rust'\n'src/SeedKey.ys'='rust'\n[dev]\nyog_api_path={:?}\n[dependencies]\nyog-abi={{path={:?}}}\n",
        api.to_string_lossy(),
        abi.to_string_lossy()
    );
    f.put("yog.toml", &config);
    f.put(
        yog_ids::project::SCRIPT_ROOT,
        include_str!("script_lib_tests/authored-mod.ys.txt"),
    );
    f.put(
        "src/lifecycle/Lifecycle.ys",
        include_str!("script_lib_tests/authored-lifecycle.ys.txt"),
    );
    f.put("src/SeedKey.ys", "public sealed class SeedKey {}");
    f.put("src/Hooks.ys", "mod Hooks { Hooks() { Server.Tick += OnTick; } public static void OnTick(Server.TickArgs args) {} }");
    f.put(
        "src/native/services.rs",
        include_str!("script_lib_tests/authored-native.rs.txt"),
    );
    f.put(
        "src/native/mod.rs",
        "pub(crate) mod services; #[cfg(test)] mod probe;",
    );
    f.put(
        "src/native/probe.rs",
        &format!(
            "{}\n{}",
            include_str!("../script/native_tests/event_probe_host.rs.txt"),
            include_str!("script_lib_tests/authored-probe.rs.txt")
        ),
    );
    let meta = parse_yog_toml(&config).unwrap();
    let targets = TargetPlan::read(&f.0, &meta).unwrap();
    assert!(targets.script_entrypoint);
    assert!(
        targets
            .rust_sources()
            .any(|source| source.name == yog_ids::project::SCRIPT_ROOT)
    );
    let resources = yres::compile(&f.0, &meta.id).unwrap();
    let built_content = content::compile(&f.0, &meta.id, &resources.refs).unwrap();
    crate::script::check_project(&f.0, &built_content.ids, &targets).unwrap();
    let unit = native::generate(&f.0, &meta, &targets).unwrap();
    assert!(matches!(unit, NativeUnit::ScriptRoot { registered: true }));
    let root = f.generated(unit);
    assert!(root.contains("YsMod::ys_ConfigureServices(builder);"));
    assert!(root.contains("configure_native: native::services::configure_native"));
    assert!(root.contains("register_native: native::services::register_native"));
    assert!(!root.contains("mod native_exports;"));
    assert!(root.contains("bind_NativeRegistration"));
    assert!(
        root.find("bind_NativeServices").unwrap()
            < root.find("YsMod::ys_ConfigureServices").unwrap()
    );
    assert!(
        f.0.join(yog_ids::project::SCRIPT_IMPORTS)
            .join("NativeServices.g.ys")
            .is_file()
    );
    assert!(root.contains("YsMod::ys_Register(registry, services);"));
    assert_eq!(
        root.matches("yog_script_native::register(registry);")
            .count(),
        1
    );
    assert!(!root.contains("\n        native::register(registry);"));
    assert!(!f.0.join("src/lib.rs").exists());
    let manifest = generate_cargo_toml(&meta, &[], &lib_path(&f.0), unit);
    f.put("obj/Cargo.toml", &manifest);
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        f.0.join("obj/Cargo.lock"),
    )
    .unwrap();
    run_probe(&f, "authored-root");
}

#[test]
fn root_routing_rejects_duplicate_and_non_native_entrypoints() {
    let f = Fixture::new();
    f.put(yog_ids::project::SCRIPT_ROOT, "public sealed class Mod {}");
    let config = "[mod]\nid='demo'\n";
    let meta = parse_yog_toml(config).unwrap();
    let targets = TargetPlan::read(&f.0, &meta).unwrap();
    assert!(targets.script_entrypoint);
    assert!(
        targets
            .rust_sources()
            .any(|source| source.name == yog_ids::project::SCRIPT_ROOT)
    );
    let shared = parse_yog_toml(&format!("{config}[script]\ntarget='shared'\n")).unwrap();
    assert!(TargetPlan::read(&f.0, &shared).unwrap().script_entrypoint);
    let error = native::generate(&f.0, &meta, &targets).err().unwrap();
    assert!(error.contains("ConfigureServices"), "{error}");
    let nonnative =
        parse_yog_toml(&format!("{config}[script.files]\n'src/Mod.ys'='jvm'\n")).unwrap();
    assert!(
        TargetPlan::read(&f.0, &nonnative)
            .err()
            .unwrap()
            .contains("must target Rust")
    );
    f.put("src/lib.rs", "");
    assert!(
        TargetPlan::read(&f.0, &meta)
            .err()
            .unwrap()
            .contains("cannot both")
    );
    fs::remove_file(f.0.join("src/lib.rs")).unwrap();
    // The existing explicit host-owned transition is left unchanged.
    f.put("src/native/entrypoint.rs", "");
    assert!(!TargetPlan::read(&f.0, &meta).unwrap().script_entrypoint);
}
