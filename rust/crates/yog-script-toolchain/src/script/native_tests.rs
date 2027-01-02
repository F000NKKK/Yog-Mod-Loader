use super::*;
use crate::project::{cargo_toml::generate_cargo_toml, manifest::parse_yog_toml};
use std::{path::PathBuf, process::Command};

const CONFIG: &str =
    "[mod]\nid='mixed-probe'\n[script]\ntarget='jvm'\n[script.files]\n'src/CellState.ys'='rust'\n";
const CELL: &str = "public record CellState(i32 Value);";
const UI: &str = "public static class Ui { public static i32 Run() => 23; }";

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("yog mixed проект-{}-{nonce}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("yog.toml"), CONFIG).unwrap();
        fs::write(root.join("src/CellState.ys"), CELL).unwrap();
        fs::write(root.join("src/Ui.ys"), UI).unwrap();
        Self(root)
    }
    fn generate(&self, config: &str) -> Result<NativeUnit, String> {
        let meta = parse_yog_toml(config).unwrap();
        let plan = TargetPlan::read(&self.0, &meta)?;
        generate(&self.0, &meta, &plan)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn export_discovery_refreshes_native_manifest_with_current_sdk() {
    let f = Fixture::new();
    let meta = parse_yog_toml(&format!("{CONFIG}\n[dev]\nyog_api_path='/previous-sdk'\n")).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    let directory = f.0.join(yog_ids::project::SCRIPT_NATIVE);
    fs::create_dir_all(&directory).unwrap();
    let manifest = directory.join(MANIFEST);
    let source = directory.join(SOURCE);
    fs::write(&source, "// previous generation").unwrap();
    fs::write(&manifest, format!(
        "[package]\nname='{CRATE}'\nversion='0.1.0'\n[lib]\npath='{SOURCE}'\n[dependencies]\nyog-api={{path='/previous-sdk'}}\nyog-di='0.1.0'\nyog-script-runtime='0.1.0'\n"
    )).unwrap();
    let current =
        parse_yog_toml(&format!("{CONFIG}\n[dev]\nyog_api_path='/current-sdk'\n")).unwrap();
    assert!(matches!(
        refresh_linked_manifest(&f.0, &current, &plan).unwrap(),
        NativeUnit::Linked
    ));
    let refreshed = fs::read_to_string(&manifest).unwrap();
    assert!(refreshed.contains(&current.api_line()));
    assert!(!refreshed.contains("/previous-sdk"));
    assert!(refreshed.contains(&format!("yog-di = {DI_VERSION:?}")));
    assert!(refreshed.contains(&format!("yog-script-runtime = {RUNTIME_VERSION:?}")));
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "// previous generation"
    );
    let mut registry = parse_yog_toml(CONFIG).unwrap();
    registry.yog_api_version = Some("0.110.12".into());
    refresh_linked_manifest(&f.0, &registry, &plan).unwrap();
    assert!(
        fs::read_to_string(&manifest)
            .unwrap()
            .contains(&registry.api_line())
    );
    // A project switched entirely to JVM doesn't need the stale native crate.
    let jvm = parse_yog_toml("[mod]\nid='mixed-probe'\n[script]\ntarget='jvm'\n").unwrap();
    let jvm_plan = TargetPlan::read(&f.0, &jvm).unwrap();
    assert!(matches!(
        refresh_linked_manifest(&f.0, &jvm, &jvm_plan).unwrap(),
        NativeUnit::Absent
    ));
}

#[test]
fn mixed_project_links_the_generated_public_rust_surface() {
    let f = Fixture::new();
    fs::create_dir_all(f.0.join("src/with space")).unwrap();
    fs::write(
        f.0.join("src/with space/Extra.ys"),
        "public record Extra(i32 Value);",
    )
    .unwrap();
    let config = format!("{CONFIG}'src/with space/Extra.ys'='rust'\n");
    let meta = parse_yog_toml(&config).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    let unit = generate(&f.0, &meta, &plan).unwrap();
    let jvm = plan.jvm_sources(&f.0).unwrap();
    assert_eq!(
        jvm.iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["src/Ui.ys"]
    );
    crate::script::check_project(&f.0, &[], &plan).unwrap();
    let obj = f.0.join(yog_ids::project::OBJ);
    let graph = generate_cargo_toml(&meta, &[], "../src/lib.rs", unit);
    assert!(graph.contains(&unit.dependency()));
    let native = obj.join(CRATE).join(SOURCE);
    let generated = fs::read_to_string(&native).unwrap();
    assert!(generated.contains("include!(\"../script-generated/rust/src/CellState.g.rs\");"));
    assert!(!generated.contains("pub struct YsCellState"));
    assert!(!generated.contains("Ui"));
    assert!(
        generated.contains("include!(\"../script-generated/rust/src/with space/Extra.g.rs\");")
    );
    let preview =
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("rust/src/CellState.g.rs");
    let fragment = fs::read_to_string(&preview).unwrap();
    assert!(!generated.contains(&fragment));
    assert!(fragment.contains("pub struct YsCellState"));
    let java = crate::script::jvm::generate(&f.0, &meta, &[], &plan).unwrap();
    let java_preview =
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("jvm/src/Ui.g.java");
    assert_eq!(
        fs::read_to_string(&java_preview).unwrap(),
        java.files()[0].class.source
    );
    assert!(
        !f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("jvm/src/CellState.g.java")
            .exists()
    );

    // The dependency line is exactly the one the mod's Cargo graph gets.
    // Compile it from a separate authored crate, without downloading APIs.
    fs::write(obj.join(MANIFEST), format!("[package]\nname='probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\n{}\n[[bin]]\nname='probe'\npath='../src/probe.rs'\n",unit.dependency())).unwrap();
    fs::write(f.0.join("src/probe.rs"), "use yog_script_native::{YsCellState,YsExtra}; fn main() { let cell=YsCellState::new(23); assert_eq!(cell.ys_Value(),23); assert_eq!(YsExtra::new(42).ys_Value(),42); }").unwrap();
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&obj)
        .env("CARGO_TARGET_DIR", obj.join("target"))
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // Cargo must use that exact per-source file, not a stale aggregate.
    fs::remove_file(&preview).unwrap();
    let missing = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&obj)
        .env("CARGO_TARGET_DIR", obj.join("target"))
        .args(["check", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("CellState.g.rs"));
    f.generate(&config).unwrap();
    let release = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&obj)
        .env("CARGO_TARGET_DIR", obj.join("target"))
        .args(["run", "--release", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        release.status.success(),
        "{}",
        String::from_utf8_lossy(&release.stderr)
    );
    f.generate(&format!("{config}\n[sdk]\nversion='1.0.0'\n"))
        .unwrap();
    assert!(
        fs::read_to_string(&native)
            .unwrap()
            .starts_with("// Generated by yog. SDK: 1.0.0")
    );
    let absent = f.generate("[mod]\nid='mixed-probe'\n").unwrap();
    assert!(absent.dependency().is_empty());
    assert!(!native.exists());
    assert!(!preview.exists());
    let meta = parse_yog_toml("[mod]\nid='mixed-probe'").unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    crate::script::jvm::generate(&f.0, &meta, &[], &plan).unwrap();
    assert!(
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("jvm/src/CellState.g.java")
            .exists()
    );
    assert!(!obj.join(CRATE).join(MANIFEST).exists());
}

#[test]
fn cross_target_types_fail_and_provider_generation_uses_the_wire_contract() {
    let f = Fixture::new();
    let meta = parse_yog_toml(CONFIG).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    fs::write(
        f.0.join("src/Ui.ys"),
        "public static class Ui { public static i32 Run() => new CellState(23).Value; }",
    )
    .unwrap();
    assert!(
        crate::script::check_project(&f.0, &[], &plan).is_ok(),
        "a running build keeps its original source snapshot"
    );
    let changed = TargetPlan::read(&f.0, &meta).unwrap();
    assert!(crate::script::check_project(&f.0, &[], &changed).is_err());
    fs::write(f.0.join("src/CellState.ys"), "using Yog.Native; mod CellState { [Provide(\"test:probe\")] public static i32 Run(i32 n) => n; }").unwrap();
    let unit = f.generate(CONFIG).unwrap();
    assert!(matches!(unit, NativeUnit::Registered));
    let source =
        fs::read_to_string(f.0.join(yog_ids::project::OBJ).join(CRATE).join(SOURCE)).unwrap();
    assert!(source.contains("#[data(rename = \"n\")]"));
    assert!(source.contains("::yog_api::__yog_serve::<__YogNativeRequest0, i32>"));
    assert!(source.contains("registry.provide_export(\"test\""));
    crate::project::script_lib::write(&f.0, false, unit).unwrap();
    let root = fs::read_to_string(crate::project::script_lib::root_file(&f.0)).unwrap();
    assert!(root.contains("yog_script_native::register(registry);"));
}

#[test]
fn mixed_project_jar_executes_only_the_jvm_partition() {
    let Some(jdk) = std::env::var_os("YOG_TEST_JDK").or_else(|| std::env::var_os("JAVA_HOME"))
    else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK required"
        );
        eprintln!("SKIPPED: no JDK for mixed project jar");
        return;
    };
    let api =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api/build/libs/yog-java-api.jar");
    if !api.is_file() {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "Java API jar required"
        );
        eprintln!("SKIPPED: no Java API jar");
        return;
    }
    let f = Fixture::new();
    let meta = parse_yog_toml(CONFIG).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    let jdk = PathBuf::from(jdk);
    let java_tool = |name| {
        jdk.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let jar = f.0.join("mixed.jar");
    let work = f.0.join("jvm");
    let generated = crate::script::jvm::generate(&f.0, &meta, &[], &plan).unwrap();
    let build = yog_script_build::JvmCompile {
        javac: &java_tool("javac"),
        release: 17,
        classpath: std::slice::from_ref(&api),
        work: &work,
    };
    let preview =
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("jvm/src/Ui.g.java");
    let published = std::slice::from_ref(&preview);
    let bytes = fs::read(&preview).unwrap();
    yog_script_build::compile_published_jar(&generated, published, &build, &jar).unwrap();
    assert!(!work.join("java").exists(), "no second Java source tree");
    assert_eq!(fs::read(&preview).unwrap(), bytes);
    let list = fs::read_to_string(work.join("sources.list")).unwrap();
    assert!(list.contains(std::path::absolute(&preview).unwrap().to_str().unwrap()));
    fs::write(&preview, "not the same generated input").unwrap();
    let rejected =
        yog_script_build::compile_published_jar(&generated, published, &build, &jar).unwrap_err();
    assert!(
        rejected
            .iter()
            .any(|d| d.to_string().contains("changed after publication"))
    );
    fs::write(&preview, &bytes).unwrap();
    // Same physical generated input for another Java release.
    let release21 = yog_script_build::JvmCompile {
        release: 21,
        ..build
    };
    let jar21 = f.0.join("mixed21.jar");
    yog_script_build::compile_published_jar(&generated, published, &release21, &jar21).unwrap();
    assert_eq!(fs::read(&preview).unwrap(), bytes);
    let mut archive21 = zip::ZipArchive::new(fs::File::open(&jar21).unwrap()).unwrap();
    let mut header = [0; 8];
    std::io::Read::read_exact(
        &mut archive21
            .by_name("yogscript/mixed_probe/UiScript$Ui.class")
            .unwrap(),
        &mut header,
    )
    .unwrap();
    assert_eq!(u16::from_be_bytes([header[6], header[7]]), 65);
    let mut archive = zip::ZipArchive::new(fs::File::open(&jar).unwrap()).unwrap();
    assert!(
        archive
            .by_name("yogscript/mixed_probe/UiScript$Ui.class")
            .is_ok()
    );
    assert!(
        archive
            .file_names()
            .all(|name| !name.unwrap().contains("CellState"))
    );
    let caller = f.0.join("Probe.java");
    fs::write(&caller, "class Probe { public static void main(String[] args) { if (yogscript.mixed_probe.UiScript.Ui.Run() != 23) throw new AssertionError(); } }").unwrap();
    for jar in [&jar, &jar21] {
        let output = Command::new(java_tool("java"))
            .arg("--class-path")
            .arg(std::env::join_paths([jar, &api]).unwrap())
            .arg(&caller)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn boolean_array_service_uses_the_generated_shared_frame() {
    let f = Fixture::new();
    fs::write(f.0.join("src/CellState.ys"), "using Yog.Native; mod CellState { [Provide(\"test:flags\")] public static bool[] Run() => new bool[0]; }").unwrap();
    let unit = f.generate(CONFIG).expect("typed bool[] provider");
    assert!(matches!(unit, NativeUnit::Registered));
}

#[test]
fn colliding_java_wrappers_are_rejected_without_overwriting_sources() {
    let f = Fixture::new();
    for dir in ["one", "two"] {
        fs::create_dir_all(f.0.join("src").join(dir)).unwrap();
    }
    fs::write(f.0.join("src/one/Graph Camera.ys"), "public class First {}").unwrap();
    fs::write(f.0.join("src/two/GraphCamera.ys"), "public class Second {}").unwrap();
    let meta = parse_yog_toml(CONFIG).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    let error = crate::script::jvm::generate(&f.0, &meta, &[], &plan)
        .err()
        .unwrap();
    assert!(error.contains("did not generate JVM source"));
    assert!(!f.0.join(yog_ids::project::SCRIPT_GENERATED).exists());
}

#[test]
fn actual_native_fragment_has_precise_debug_anchors_and_prunes_them() {
    let f = Fixture::new();
    let authored = "// 🚀\r\npublic sealed class CellState {\r\n  public readonly i32 Run(i32 input) {\r\n    let mut total = input;\r\n    if (total > 0) {\r\n        total += 3;\r\n    }\r\n    return total;\r\n  }\r\n}\r\n";
    fs::write(f.0.join("src/CellState.ys"), authored).unwrap();
    f.generate(CONFIG).unwrap();
    let base =
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("rust/src");
    let generated = base.join("CellState.g.rs");
    let mapping = base.join("CellState.g.rs.map.json");
    let code = fs::read_to_string(&generated).unwrap();
    let map: serde_json::Value = serde_json::from_slice(&fs::read(&mapping).unwrap()).unwrap();
    assert_eq!(map["version"], 1);
    assert_eq!(map["source"], "src/CellState.ys");
    assert_eq!(
        map["generated"],
        "obj/script-generated/rust/src/CellState.g.rs"
    );
    let entries = map["mappings"].as_array().unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry["sourceLine"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [4, 5, 6, 8]
    );
    for entry in entries {
        let line = entry["generatedLine"].as_u64().unwrap() as usize;
        assert!(
            code.lines()
                .nth(line - 1)
                .unwrap()
                .contains("/*yog-source:")
        );
    }
    let anchor = &entries[3];
    assert_eq!(anchor["sourceColumnUtf16"], 5);
    let probe = f.0.join("src/probe.rs");
    let native = f.0.join("obj/yog-script-native/native.g.rs");
    fs::write(&probe, format!("include!({:?}); fn main() {{ assert_eq!(YsCellState::new().ys_Run(std::hint::black_box(7)), 10); }}", native.to_string_lossy())).unwrap();
    let executable =
        f.0.join(format!("debug-probe{}", std::env::consts::EXE_SUFFIX));
    let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition=2024", "-g"])
        .arg(&probe)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(Command::new(&executable).status().unwrap().success());
    #[cfg(target_os = "linux")]
    if let Ok(dwarf) = Command::new("readelf")
        .arg("--debug-dump=decodedline")
        .arg(&executable)
        .output()
    {
        assert!(dwarf.status.success());
        let return_line = anchor["generatedLine"].as_u64().unwrap().to_string();
        let dwarf = String::from_utf8_lossy(&dwarf.stdout);
        assert!(
            dwarf.lines().any(|line| {
                let columns = line.split_whitespace().collect::<Vec<_>>();
                columns.len() >= 3 && columns[0] == "CellState.g.rs" && columns[1] == return_line
            }),
            "generated return line missing from real DWARF"
        );
    }
    let old = map["sourceFingerprint"].clone();
    fs::write(f.0.join("src/CellState.ys"), format!("\n{authored}")).unwrap();
    f.generate(CONFIG).unwrap();
    let next: serde_json::Value = serde_json::from_slice(&fs::read(&mapping).unwrap()).unwrap();
    assert_ne!(next["sourceFingerprint"], old);
    assert_eq!(next["mappings"][3]["sourceLine"], 9);
    f.generate("[mod]\nid='mixed-probe'\n").unwrap();
    assert!(!mapping.exists());
}

#[test]
fn loaded_native_owns_its_map_after_check_regenerates_workspace() {
    let f = Fixture::new();
    let first = "public sealed class CellState { public i32 Run(i32 input) { return input + 1; } }";
    fs::write(f.0.join("src/CellState.ys"), first).unwrap();
    let unit = f.generate(CONFIG).unwrap();
    let obj = f.0.join(yog_ids::project::OBJ);
    fs::write(obj.join(MANIFEST), format!(
        "[package]\nname='map-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\n{}\n[lib]\ncrate-type=['cdylib']\npath='../src/probe.rs'\n",
        unit.dependency()
    )).unwrap();
    fs::write(f.0.join("src/probe.rs"),
        "#[unsafe(no_mangle)] pub extern \"C\" fn probe(input: i32) -> i32 { yog_script_native::YsCellState::new().ys_Run(input) }"
    ).unwrap();
    let feature = debug_feature(&obj).unwrap();
    let native = obj.join("target/release").join(format!(
        "{}map_probe{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    let build = |debug: bool, action: &str| {
        let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cargo
            .current_dir(&obj)
            .env("CARGO_TARGET_DIR", obj.join("target"))
            .args([action, "--release", "--offline", "--quiet"]);
        if debug {
            cargo
                .env("CARGO_PROFILE_RELEASE_DEBUG", "true")
                .env("CARGO_PROFILE_RELEASE_STRIP", "none")
                .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "0")
                .env("CARGO_PROFILE_RELEASE_LTO", "false");
            cargo.args(["--features", &feature]);
        }
        let output = cargo.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let read = |path: &Path| -> serde_json::Value {
        serde_json::from_str(
            &yog_symbols::native_script_source_map(path)
                .unwrap()
                .unwrap(),
        )
        .unwrap()
    };
    let sidecar = obj.join("script-generated/rust/src/CellState.g.rs.map.json");
    let current =
        || -> serde_json::Value { serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap() };
    build(true, "build");
    let snapshot_a = obj.join(format!("loaded-a{}", std::env::consts::DLL_SUFFIX));
    fs::copy(&native, &snapshot_a).unwrap();
    let map_a = read(&snapshot_a);
    let symbols_a = yog_symbols::SymbolTable::load(&snapshot_a).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(symbols_a.script_source_map().unwrap()).unwrap(),
        map_a
    );
    // SAFETY: this test built the library above and owns its exported C ABI.
    let loaded_a = unsafe { libloading::Library::new(&snapshot_a) }.unwrap();
    let probe_a = unsafe { loaded_a.get::<unsafe extern "C" fn(i32) -> i32>(b"probe") }.unwrap();
    assert_eq!(unsafe { probe_a(10) }, 11);
    assert_eq!(map_a["maps"][0], current());
    let a_bytes = fs::read(&snapshot_a).unwrap();

    // A check updates both text fingerprints and the on-disk sidecar, but
    // cannot change the metadata linked into the loaded native A.
    let second = format!("// edited before reload\n{}", first.replace("+ 1", "+ 7"));
    fs::write(f.0.join("src/CellState.ys"), second).unwrap();
    f.generate(CONFIG).unwrap();
    build(true, "check");
    let map_b = current();
    assert_ne!(
        map_a["maps"][0]["sourceFingerprint"],
        map_b["sourceFingerprint"]
    );
    assert_ne!(
        map_a["maps"][0]["generatedFingerprint"],
        map_b["generatedFingerprint"]
    );
    assert_eq!(read(&snapshot_a), map_a);
    assert_eq!(fs::read(&native).unwrap(), a_bytes);
    build(true, "build");
    let snapshot_b = obj.join(format!("loaded-b{}", std::env::consts::DLL_SUFFIX));
    fs::copy(&native, &snapshot_b).unwrap();
    let loaded_b = unsafe { libloading::Library::new(&snapshot_b) }.unwrap();
    let probe_b = unsafe { loaded_b.get::<unsafe extern "C" fn(i32) -> i32>(b"probe") }.unwrap();
    assert_eq!(unsafe { probe_a(10) }, 11);
    assert_eq!(unsafe { probe_b(10) }, 17);
    let symbols_b = yog_symbols::SymbolTable::load(&snapshot_b).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(symbols_b.script_source_map().unwrap()).unwrap()
            ["maps"][0],
        map_b
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(symbols_a.script_source_map().unwrap()).unwrap(),
        map_a
    );
    assert_eq!(read(&snapshot_b)["maps"][0], map_b);
    assert_eq!(read(&snapshot_a), map_a);
    drop(loaded_b);
    drop(loaded_a);

    // Normal builds do not export the debug-map section.
    build(false, "build");
    assert!(
        yog_symbols::native_script_source_map(&native)
            .unwrap()
            .is_none()
    );
}

#[test]
fn async_source_selects_the_runtime_dependency_without_a_user_switch() {
    let f = Fixture::new();
    let config = format!("{CONFIG}'src/Pending.ys'='rust'\n");
    fs::write(
        f.0.join("src/Pending.ys"),
        "using System.Threading.Tasks; public sealed class Pending { public static async Task<i32> Run(Task<i32> input) => await input; }",
    ).unwrap();
    f.generate(&config).unwrap();
    let unit = f.0.join(yog_ids::project::SCRIPT_NATIVE);
    let manifest = fs::read_to_string(unit.join(MANIFEST)).unwrap();
    assert!(manifest.contains(&format!("yog-script-runtime = {RUNTIME_VERSION:?}")));
    assert!(!manifest.contains("yog-di"));
    let generated = fs::read_to_string(unit.join(SOURCE)).unwrap();
    assert_eq!(
        generated.matches("pub const fn yog_scheduler_plan").count(),
        1
    );
    let fragment =
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("rust/src/Pending.g.rs");
    assert!(
        fs::read_to_string(fragment)
            .unwrap()
            .contains("::yog_script_runtime::Task::start")
    );
    f.generate(CONFIG).unwrap();
    let manifest = fs::read_to_string(unit.join(MANIFEST)).unwrap();
    assert!(!manifest.contains("yog-script-runtime"));
    assert!(
        !fs::read_to_string(unit.join(SOURCE))
            .unwrap()
            .contains("yog_scheduler_plan")
    );
}

#[test]
fn shared_models_are_actual_inputs_to_both_compilers() {
    let f = Fixture::new();
    let config = "[mod]\nid='mixed-probe'\n[script.files]\n'src/CellState.ys'='shared'\n'src/Column.ys'='shared'\n'src/Stamp.ys'='shared'\n'src/Position.ys'='shared'\n'src/NativeReader.ys'='rust'\n";
    fs::write(
        f.0.join("src/Column.ys"),
        r#"
        public sealed class Column {
            private readonly i32[] _ranks;
            private readonly i32 _count;
            public Column(i32[] ranks, i32 count) { _ranks = move ranks; _count = count; }
            public i32 Count => _count;
            public i32 this[i32 index] { get => _ranks[index]; }
        }
    "#,
    )
    .unwrap();
    fs::write(
        f.0.join("src/Stamp.ys"),
        r#"
        public readonly struct Stamp(u64 version) {
            public readonly u64 Version = version;
            public readonly bool Newer(u64? previous) {
                if (previous == null) { return true; }
                return Version > previous;
            }
        }
        "#,
    )
    .unwrap();
    fs::write(
        f.0.join("src/Position.ys"),
        r#"
        public struct Position(i32 x, i32 y) {
            public i32 X = x;
            public i32 Y = y;
            public readonly i32 Sum() => X + Y;
            public static i32 CopyCheck(Position original) {
                let mut copy = original;
                copy.X = 23;
                return original.Sum() * 100 + copy.Sum();
            }
        }
        "#,
    )
    .unwrap();
    fs::write(f.0.join("src/NativeReader.ys"), "public sealed class NativeReader { public readonly i32 Read(in Column column, CellState state) => column[0] + column.Count + state.Value; }").unwrap();
    fs::write(
        f.0.join("src/Ui.ys"),
        r#"
        public static class Ui {
            public static i32 Run() {
                let a = new i32[2];
                a[0] = 23; a[1] = 7;
                let column = new Column(move a, 2);
                return column[0] + column.Count + new CellState(7).Value;
            }
        }
    "#,
    )
    .unwrap();
    let meta = parse_yog_toml(config).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    assert!(matches!(
        generate(&f.0, &meta, &plan).unwrap(),
        NativeUnit::Linked
    ));
    crate::script::check_project(&f.0, &[], &plan).unwrap();
    let obj = f.0.join(yog_ids::project::OBJ);
    let native = obj.join(CRATE).join(SOURCE);
    let generated = fs::read_to_string(&native).unwrap();
    for file in ["CellState", "Column", "Stamp", "Position", "NativeReader"] {
        assert!(generated.contains(&format!("src/{file}.g.rs")));
    }
    assert!(!generated.contains("Ui.g.rs"));
    let java = crate::script::jvm::generate(&f.0, &meta, &[], &plan).unwrap();
    let published: Vec<_> = ["CellState", "Column", "Position", "Stamp", "Ui"]
        .iter()
        .map(|name| {
            f.0.join(yog_ids::project::SCRIPT_GENERATED)
                .join(format!("jvm/src/{name}.g.java"))
        })
        .collect();
    assert!(published.iter().all(|p| p.is_file()));
    assert!(
        !f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("jvm/src/NativeReader.g.java")
            .exists()
    );

    // Compile from the actual generated Rust inputs, through a separate host crate.
    fs::write(obj.join(MANIFEST), "[package]\nname='shared-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-script-native={path='yog-script-native'}\n[[bin]]\nname='probe'\npath='../src/probe.rs'\n").unwrap();
    fs::write(f.0.join("src/probe.rs"), "use yog_script_native::{YsCellState,YsColumn,YsStamp,YsPosition,YsNativeReader};fn main(){let column=YsColumn::new(vec![23,7],2);assert_eq!(YsNativeReader::new().ys_Read(&column,YsCellState::new(7)),32);let stamp=YsStamp::new(u64::MAX);assert!(stamp.ys_Newer(None));assert!(stamp.ys_Newer(Some(1u64<<63)));assert!(!stamp.ys_Newer(Some(u64::MAX)));let mut pos=YsPosition::new(7,11);assert_eq!(YsPosition::ys_CopyCheck(pos),1834);pos.f_X=23;assert_eq!(pos.ys_Sum(),34)}").unwrap();
    for release in [false, true] {
        let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        command
            .current_dir(&obj)
            .env("CARGO_TARGET_DIR", obj.join("target"))
            .args(["run", "--offline", "--quiet"]);
        if release {
            command.arg("--release");
        }
        let result = command.output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let Some(jdk) = std::env::var_os("YOG_TEST_JDK").or_else(|| std::env::var_os("JAVA_HOME"))
    else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK required"
        );
        return;
    };
    let api =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api/build/libs/yog-java-api.jar");
    assert!(api.is_file(), "Java API jar required");
    let jdk = PathBuf::from(jdk);
    let java_tool = |name| {
        jdk.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let jar = f.0.join("shared.jar");
    let work = f.0.join("jvm");
    let build = yog_script_build::JvmCompile {
        javac: &java_tool("javac"),
        release: 17,
        classpath: std::slice::from_ref(&api),
        work: &work,
    };
    yog_script_build::compile_published_jar(&java, &published, &build, &jar).unwrap();
    let caller = f.0.join("Probe.java");
    fs::write(&caller,"class Probe { public static void main(String[] args) { if(yogscript.mixed_probe.UiScript.Ui.Run()!=32) throw new AssertionError(); var stamp=new yogscript.mixed_probe.StampScript.Stamp(-1L); if(!stamp.Newer(null)||!stamp.Newer(Long.MIN_VALUE)||stamp.Newer(-1L)) throw new AssertionError(); var pos=new yogscript.mixed_probe.PositionScript.Position(7,11); if(yogscript.mixed_probe.PositionScript.Position.CopyCheck(pos)!=1834) throw new AssertionError(); pos.X=23; if(pos.Sum()!=34) throw new AssertionError(); } }").unwrap();
    let result = Command::new(java_tool("java"))
        .arg("--class-path")
        .arg(std::env::join_paths([&jar, &api]).unwrap())
        .arg(&caller)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn native_event_mod_registers_through_the_generated_root_and_real_api() {
    let f = Fixture::new();
    fs::remove_file(f.0.join("src/CellState.ys")).unwrap();
    fs::remove_file(f.0.join("src/Ui.ys")).unwrap();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let config = format!(
        "[mod]\nid='native-event-probe'\n[script]\ntarget='rust'\n[dev]\nyog_api_path={:?}\n",
        api.to_string_lossy()
    );
    fs::write(f.0.join("yog.toml"), &config).unwrap();
    fs::write(f.0.join("src/Lifecycle.ys"), r#"mod Lifecycle {
        Lifecycle() { Server.Tick += OnTick; Server.Started += OnStarted; Server.Saving += OnSaving; Client.Key += OnKey; }
        public static void OnTick(Server.TickArgs args) { }
        public static void OnStarted(Server.StartedArgs args) {
            let folder = args.WorldDir;
            if (folder.StartsWith("🌍/") && folder.Length == 5 && folder.LastIndexOf("м") == 3) {
                let n = 100 / (folder.IndexOf("🌍")); if (n == 999) { return; }
            }
        }
        public static void OnSaving(Server.SavingArgs args) { }
        public static void OnKey(Client.KeyArgs args) {
            if (args.Action == 1) { let n = 100 / (args.KeyCode + args.ScanCode + args.Modifiers); if (n == 999) { return; } }
        }
    }"#).unwrap();
    let meta = parse_yog_toml(&config).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    crate::script::check_project(&f.0, &[], &plan).unwrap();
    let unit = generate(&f.0, &meta, &plan).unwrap();
    assert!(matches!(unit, NativeUnit::Registered));
    crate::project::script_lib::write(&f.0, false, unit).unwrap();
    assert!(!f.0.join("src/lib.rs").exists());
    let obj = f.0.join(yog_ids::project::OBJ);
    let root = crate::project::script_lib::root_file(&f.0);
    let source = fs::read_to_string(&root).unwrap();
    fs::write(
        obj.join("probe.rs"),
        format!(
            "{}\n{}\n{}",
            source,
            include_str!("native_tests/event_probe_host.rs.txt"),
            include_str!("native_tests/event_probe.rs.txt")
        ),
    )
    .unwrap();
    let manifest = format!(
        "[package]\nname='native-event-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\n{}\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n[[bin]]\nname='probe'\npath='probe.rs'\n",
        unit.dependency(),
        api.to_string_lossy(),
        abi.to_string_lossy()
    );
    fs::write(obj.join(MANIFEST), manifest).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        obj.join("Cargo.lock"),
    )
    .unwrap();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| obj.join("target"));
    // Separate target directory from the parent test to avoid Cargo's lock.
    let target = target.join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let output = Command::new(&cargo)
            .current_dir(&obj)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("PASS actual native SDK registration")
        );
    }

    // Two script-owned mod instances, real callback ABI and a concurrent host.
    fs::remove_file(f.0.join("src/Lifecycle.ys")).unwrap();
    fs::write(
        f.0.join("src/StatefulLifecycle.ys"),
        include_str!("native_tests/StatefulLifecycle.ys.txt"),
    )
    .unwrap();
    fs::write(
        f.0.join("src/IndependentLifecycle.ys"),
        include_str!("native_tests/IndependentLifecycle.ys.txt"),
    )
    .unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    crate::script::check_project(&f.0, &[], &plan).unwrap();
    let unit = generate(&f.0, &meta, &plan).unwrap();
    crate::project::script_lib::write(&f.0, false, unit).unwrap();
    let source = fs::read_to_string(&root).unwrap();
    let host = include_str!("native_tests/event_probe_host.rs.txt");
    fs::write(
        obj.join("probe.rs"),
        format!(
            "{source}\n{host}\n{}",
            include_str!("native_tests/stateful_event_probe.rs.txt")
        ),
    )
    .unwrap();
    for profile in [&[][..], &["--release"][..]] {
        let output = Command::new(&cargo)
            .current_dir(&obj)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let report = String::from_utf8_lossy(&output.stdout);
        assert!(report.contains("1024 concurrent ticks, isolated owned state"));
        println!("{profile:?}: {report}");
    }
    fs::remove_file(f.0.join("src/StatefulLifecycle.ys")).unwrap();
    fs::remove_file(f.0.join("src/IndependentLifecycle.ys")).unwrap();
    // Restore the original host driver for the catalog compile-only pass.
    fs::write(
        obj.join("probe.rs"),
        format!(
            "{}\n{}\n{}",
            source,
            include_str!("native_tests/event_probe_host.rs.txt"),
            include_str!("native_tests/event_probe.rs.txt")
        ),
    )
    .unwrap();

    // Every currently exposed unkeyed SDK event is type-checked and its
    // generated projection compiled against the actual API (including wider
    // integer and floating fields). Do not invoke arbitrary game handlers.
    let mut groups = std::collections::BTreeSet::new();
    let mut constructor = String::new();
    let mut methods = String::new();
    let catalog = yog_event::all();
    let expected = catalog.iter().filter(|event| event.key.is_none()).count();
    for descriptor in catalog {
        let group = yog_codegen::pascal(descriptor.plane.split('/').next().unwrap());
        let member = descriptor.name;
        if !groups.insert((group.clone(), member)) {
            continue;
        }
        let event = yog_script_analyze::yog::native_event(&group, member)
            .expect("SDK event must resolve in the shared surface");
        if event.keyed {
            continue;
        }
        let handler = format!("On{group}{member}");
        constructor.push_str(&format!("{group}.{member} += {handler};\n"));
        methods.push_str(&format!(
            "public static void {handler}({} args) {{ }}\n",
            event.arguments
        ));
    }
    assert_eq!(constructor.matches(" += ").count(), expected);
    fs::write(
        f.0.join("src/Lifecycle.ys"),
        format!("mod Lifecycle {{ Lifecycle() {{ {constructor} }} {methods} }}"),
    )
    .unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    generate(&f.0, &meta, &plan).unwrap();
    let output = Command::new(&cargo)
        .current_dir(&obj)
        .env("CARGO_TARGET_DIR", &target)
        .args(["check", "--quiet", "--offline"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn stateful_mod_event_signatures_compile_and_dispatch_on_jvm() {
    let Some(jdk) = std::env::var_os("YOG_TEST_JDK").or_else(|| std::env::var_os("JAVA_HOME"))
    else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK required"
        );
        return;
    };
    let jdk = PathBuf::from(jdk);
    let java_tool = |name| {
        jdk.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let api =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api/build/libs/yog-java-api.jar");
    assert!(api.is_file(), "Java API jar required");
    let f = Fixture::new();
    fs::remove_file(f.0.join("src/CellState.ys")).unwrap();
    fs::remove_file(f.0.join("src/Ui.ys")).unwrap();
    fs::write(
        f.0.join("src/StatefulLifecycle.ys"),
        include_str!("native_tests/StatefulLifecycle.ys.txt"),
    )
    .unwrap();
    fs::write(
        f.0.join("src/IndependentLifecycle.ys"),
        include_str!("native_tests/IndependentLifecycle.ys.txt"),
    )
    .unwrap();
    fs::write(
        f.0.join("src/ScalarServiceClient.ys"),
        include_str!("native_tests/ScalarServiceClient.ys.txt"),
    )
    .unwrap();
    let meta = parse_yog_toml("[mod]\nid='mixed-probe'\n[script]\ntarget='jvm'\n").unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    crate::script::check_project(&f.0, &[], &plan).unwrap();
    let java = crate::script::jvm::generate(&f.0, &meta, &[], &plan).unwrap();
    let published = java
        .files()
        .iter()
        .map(|file| artifacts::published_input(&f.0, Backend::Java, &file.source_path))
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let jar = f.0.join("stateful.jar");
    let work = f.0.join("jvm");
    let build = yog_script_build::JvmCompile {
        javac: &java_tool("javac"),
        release: 17,
        classpath: std::slice::from_ref(&api),
        work: &work,
    };
    yog_script_build::compile_published_jar(&java, &published, &build, &jar).unwrap();
    let probe = f.0.join("StatefulJvmProbe.java");
    fs::write(
        &probe,
        include_str!("native_tests/StatefulJvmProbe.java.txt"),
    )
    .unwrap();
    let bridge = f.0.join("NativeBridge.java");
    fs::write(&bridge, "package dev.yog; public final class NativeBridge { public static native void nativeInit(String modsDir); }").unwrap();
    let classes = f.0.join("classes");
    let mut cp = vec![jar.clone(), api.clone()];
    if let Some(slf4j) = std::env::var_os("YOG_TEST_SLF4J_JAR") {
        cp.push(slf4j.into());
    }
    let result = Command::new(java_tool("javac"))
        .args(["-cp"])
        .arg(std::env::join_paths(&cp).unwrap())
        .arg("-d")
        .arg(&classes)
        .args([&bridge, &probe])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    cp.push(classes);
    let mut cmd = Command::new(java_tool("java"));
    cmd.arg("-cp")
        .arg(std::env::join_paths(&cp).unwrap())
        .arg("StatefulJvmProbe");
    let runtime = std::env::var_os("YOG_TEST_RUNTIME_LIB");
    if let Some(runtime) = &runtime {
        let empty = f.0.join("empty-mods");
        fs::create_dir(&empty).unwrap();
        cmd.arg(runtime).arg(empty);
    }
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    if runtime.is_some() {
        let report = String::from_utf8_lossy(&result.stdout);
        assert!(report.contains("PASS real JVM SDK bus, 1024 ticks and independent state"));
        println!("{report}");
    }
}

#[test]
fn native_sdk_calls_go_through_real_generated_mod_and_packed_bus() {
    let f = Fixture::new();
    fs::remove_file(f.0.join("src/CellState.ys")).unwrap();
    fs::remove_file(f.0.join("src/Ui.ys")).unwrap();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let config = format!(
        "[mod]\nid='native-sdk-probe'\n[script]\ntarget='rust'\n[dev]\nyog_api_path={:?}\n",
        api.to_string_lossy()
    );
    fs::write(f.0.join("yog.toml"), &config).unwrap();
    fs::write(
        f.0.join("src/Wiring.ys"),
        include_str!("native_tests/SdkWiring.ys.txt"),
    )
    .unwrap();
    let meta = parse_yog_toml(&config).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    crate::script::check_project(&f.0, &[], &plan).unwrap();
    let unit = generate(&f.0, &meta, &plan).unwrap();
    assert!(matches!(unit, NativeUnit::Registered));
    crate::project::script_lib::write(&f.0, false, unit).unwrap();
    let obj = f.0.join(yog_ids::project::OBJ);
    let source = fs::read_to_string(crate::project::script_lib::root_file(&f.0)).unwrap();
    let host = include_str!("native_tests/event_probe_host.rs.txt")
        .replace("    call,\n", "    call: sdk_call,\n");
    fs::write(
        obj.join("probe.rs"),
        format!(
            "{source}\n{host}\n{}",
            include_str!("native_tests/sdk_service_probe.rs.txt")
        ),
    )
    .unwrap();
    fs::write(obj.join(MANIFEST), format!("[package]\nname='native-sdk-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\n{}\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n[[bin]]\nname='probe'\npath='probe.rs'\n",unit.dependency(), api.to_string_lossy(),abi.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        obj.join("Cargo.lock"),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| obj.join("target"))
        .join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&obj)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let report = String::from_utf8_lossy(&output.stdout);
        assert!(report.contains("PASS native SDK frames"));
        println!("{profile:?}: {report}");
    }
    // A linked unit also needs the SDK even without a registered provider or event.
    fs::write(
        f.0.join("src/Wiring.ys"),
        "mod Query { static bool Loaded(string id) => Game.ModLoaded(id); }",
    )
    .unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    assert!(matches!(
        generate(&f.0, &meta, &plan).unwrap(),
        NativeUnit::Linked
    ));
    assert!(
        fs::read_to_string(obj.join(CRATE).join(MANIFEST))
            .unwrap()
            .contains("yog-api")
    );

    let mut methods = String::new();
    let mut count = 0;
    let mut owned_text_count = 0;
    let mut record_count = 0;
    for descriptor in yog_event::services() {
        let yog_data::Shape::Struct(shape) = &descriptor.shape else {
            continue;
        };
        let handle = shape
            .fields
            .first()
            .and_then(|f| yog_event::SUBJECTS.iter().find(|(key, _)| *key == f.name));
        let group = handle.map(|(_, name)| name.to_string()).unwrap_or_else(|| {
            descriptor
                .domain
                .split('/')
                .map(yog_codegen::pascal)
                .collect::<Vec<_>>()
                .join(".")
        });
        if yog_script_analyze::yog::native_service(&group, descriptor.name).is_none() {
            continue;
        }
        let Some(values) = shape
            .fields
            .iter()
            .map(|f| match (f.shape)() {
                yog_data::Shape::Str => Some("text"),
                yog_data::Shape::Bool => Some("flag"),
                yog_data::Shape::Int { min, max }
                    if min >= i64::from(i32::MIN) && max <= i64::from(i32::MAX) =>
                {
                    Some("number")
                }
                yog_data::Shape::Int { min, max }
                    if (min, max) == (i64::MIN, i64::MAX) || (min, max) == (0, 4294967295) =>
                {
                    Some("longValue")
                }
                yog_data::Shape::Float { bits: 32 } => Some("floatValue"),
                yog_data::Shape::Float { bits: 64 } => Some("doubleValue"),
                yog_data::Shape::Struct(s) if s.name == "BlockPos" => {
                    Some("new BlockPos(number, number, number)")
                }
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        fn scalar_reply(shape: &yog_data::Shape) -> bool {
            match shape {
                yog_data::Shape::Bool | yog_data::Shape::Float { .. } => true,
                yog_data::Shape::Int { min, max } => {
                    (*min, *max) == (i64::from(i32::MIN), i64::from(i32::MAX))
                        || (*min, *max) == (i64::MIN, i64::MAX)
                }
                _ => false,
            }
        }
        // Independently enumerate flat optional SDK records whose fields
        // fit the native scalar/text projection subset. Compile every field
        // through the actual generated Rust crate, not just string inspection.
        if let yog_data::Shape::Optional(inner) = &descriptor.reply
            && let yog_data::Shape::Struct(record) = inner()
        {
            let fields = record
                .fields
                .iter()
                .map(|field| {
                    let field_name = yog_codegen::pascal(field.name);
                    match (field.shape)() {
                        yog_data::Shape::Str | yog_data::Shape::Atom => {
                            Some(format!("r.{field_name}.Length >= 0"))
                        }
                        yog_data::Shape::Bool => {
                            Some(format!("(r.{field_name} || !r.{field_name})"))
                        }
                        yog_data::Shape::Float { bits: 32 | 64 } => {
                            Some(format!("r.{field_name} == r.{field_name}"))
                        }
                        yog_data::Shape::Int { min, max }
                            if matches!(
                                (min, max),
                                (-128, 127)
                                    | (0, 255)
                                    | (-32768, 32767)
                                    | (0, 65535)
                                    | (-2147483648, 2147483647)
                                    | (0, 4294967295)
                                    | (i64::MIN, i64::MAX)
                            ) =>
                        {
                            Some(format!("r.{field_name} == r.{field_name}"))
                        }
                        _ => None,
                    }
                })
                .collect::<Option<Vec<_>>>();
            if let Some(fields) = fields {
                let (receiver, args) = if handle.is_some() {
                    (format!("new {group}({})", values[0]), &values[1..])
                } else {
                    (group.clone(), values.as_slice())
                };
                let comparison = if fields.is_empty() {
                    "true".to_owned()
                } else {
                    fields.join(" && ")
                };
                methods.push_str(&format!("static bool Record{record_count}(string text, bool flag, i32 number, i64 longValue, f32 floatValue, f64 doubleValue) {{ let r = {receiver}.{}({}); if (r == null) {{ return false; }} return {comparison}; }}\n",descriptor.name,args.join(", ")));
                record_count += 1;
            }
        }
        let supported = match &descriptor.reply {
            yog_data::Shape::Optional(inner) => {
                let shape = inner();
                scalar_reply(&shape)
                    || matches!(
                        shape,
                        yog_data::Shape::Str
                            | yog_data::Shape::Int {
                                min: 0,
                                max: 255 | 4294967295
                            }
                    )
            }
            s => scalar_reply(s),
        };
        if !supported {
            continue;
        }
        let (receiver, args) = if handle.is_some() {
            (format!("new {group}({})", values[0]), &values[1..])
        } else {
            (group, values.as_slice())
        };
        let args = args.join(", ");
        methods.push_str(&format!("static void Call{count}(string text, bool flag, i32 number, i64 longValue, f32 floatValue, f64 doubleValue) {{ {receiver}.{}({args}); }}\n",descriptor.name));
        if matches!(&descriptor.reply, yog_data::Shape::Optional(inner) if matches!(inner(), yog_data::Shape::Str))
        {
            methods.push_str(&format!("static string? Owned{owned_text_count}(string text, bool flag, i32 number, i64 longValue, f32 floatValue, f64 doubleValue) => {receiver}.{}({args});\n",descriptor.name));
            owned_text_count += 1;
        }
        count += 1;
    }
    assert!(count > 10);
    assert!(owned_text_count > 1);
    assert!(record_count > 0);
    fs::write(
        f.0.join("src/Wiring.ys"),
        format!("mod Catalog {{ {methods} }}"),
    )
    .unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    assert!(matches!(
        generate(&f.0, &meta, &plan).unwrap(),
        NativeUnit::Linked
    ));
    let result = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(obj.join(CRATE))
        .env("CARGO_TARGET_DIR", &target)
        .args(["check", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    println!(
        "PASS {count} catalog service signatures, {owned_text_count} owned nullable text returns and {record_count} flat optional record projections compile against real SDK"
    );
}

#[test]
fn same_sdk_wiring_source_compiles_and_calls_jvm_bus() {
    let Some(jdk) = std::env::var_os("YOG_TEST_JDK").or_else(|| std::env::var_os("JAVA_HOME"))
    else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK required"
        );
        return;
    };
    let jdk = PathBuf::from(jdk);
    let java_tool = |name| {
        jdk.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let api =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api/build/libs/yog-java-api.jar");
    assert!(api.is_file(), "Java API jar required");
    let f = Fixture::new();
    fs::remove_file(f.0.join("src/CellState.ys")).unwrap();
    fs::remove_file(f.0.join("src/Ui.ys")).unwrap();
    fs::write(
        f.0.join("src/Wiring.ys"),
        include_str!("native_tests/SdkWiring.ys.txt"),
    )
    .unwrap();
    let meta = parse_yog_toml("[mod]\nid='native-sdk-probe'\n[script]\ntarget='jvm'\n").unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    let java = crate::script::jvm::generate(&f.0, &meta, &[], &plan).unwrap();
    let published =
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("jvm/src/Wiring.g.java");
    let jar = f.0.join("wiring.jar");
    let work = f.0.join("jvm");
    let build = yog_script_build::JvmCompile {
        javac: &java_tool("javac"),
        release: 17,
        classpath: std::slice::from_ref(&api),
        work: &work,
    };
    yog_script_build::compile_published_jar(&java, &[published], &build, &jar).unwrap();
    let probe = f.0.join("SdkWiringJvmProbe.java");
    fs::write(
        &probe,
        include_str!("native_tests/SdkWiringJvmProbe.java.txt"),
    )
    .unwrap();
    let bridge = f.0.join("NativeBridge.java");
    fs::write(&bridge,"package dev.yog; public final class NativeBridge { public static native void nativeInit(String modsDir); }").unwrap();
    let classes = f.0.join("classes");
    let mut cp = vec![jar, api];
    if let Some(slf4j) = std::env::var_os("YOG_TEST_SLF4J_JAR") {
        cp.push(slf4j.into());
    }
    let result = Command::new(java_tool("javac"))
        .arg("-cp")
        .arg(std::env::join_paths(&cp).unwrap())
        .arg("-d")
        .arg(&classes)
        .args([&bridge, &probe])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    cp.push(classes);
    let mut cmd = Command::new(java_tool("java"));
    cmd.arg("-cp")
        .arg(std::env::join_paths(&cp).unwrap())
        .arg("SdkWiringJvmProbe");
    let runtime = std::env::var_os("YOG_TEST_RUNTIME_LIB");
    if let Some(runtime) = &runtime {
        let empty = f.0.join("empty-mods");
        fs::create_dir(&empty).unwrap();
        cmd.arg(runtime).arg(empty);
    }
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    if runtime.is_some() {
        let report = String::from_utf8_lossy(&result.stdout);
        assert!(report.contains("PASS JVM SDK frames"));
        println!("{report}");
    }
}

#[test]
fn native_rust_imports_call_actual_rust_exports_through_the_packed_bus() {
    let f = Fixture::new();
    fs::remove_file(f.0.join("src/CellState.ys")).unwrap();
    fs::remove_file(f.0.join("src/Ui.ys")).unwrap();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let config = format!(
        "[mod]\nid='native-import-probe'\n[script]\ntarget='rust'\n[dev]\nyog_api_path={:?}\n",
        api.to_string_lossy()
    );
    fs::write(f.0.join("yog.toml"), &config).unwrap();
    for (name, body) in [
        (
            "ImportPosition.ys",
            include_str!("native_tests/ImportPosition.ys.txt"),
        ),
        (
            "RustImports.ys",
            include_str!("native_tests/RustImports.ys.txt"),
        ),
        (
            "Caller.ys",
            include_str!("native_tests/RustImportCaller.ys.txt"),
        ),
    ] {
        fs::write(f.0.join("src").join(name), body).unwrap();
    }
    let meta = parse_yog_toml(&config).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    crate::script::check_project(&f.0, &[], &plan).unwrap();
    let unit = generate(&f.0, &meta, &plan).unwrap();
    assert!(matches!(unit, NativeUnit::Linked));
    let obj = f.0.join(yog_ids::project::OBJ);
    assert!(
        fs::read_to_string(obj.join(CRATE).join(MANIFEST))
            .unwrap()
            .contains("yog-api")
    );
    let host = include_str!("native_tests/event_probe_host.rs.txt")
        .replace("    call,\n", "    call: import_call,\n");
    fs::write(
        obj.join("probe.rs"),
        format!(
            "{host}\n{}",
            include_str!("native_tests/rust_import_probe.rs.txt")
        ),
    )
    .unwrap();
    fs::write(obj.join(MANIFEST), format!("[package]\nname='native-import-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\n{}\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n[[bin]]\nname='probe'\npath='probe.rs'\n",unit.dependency(), api.to_string_lossy(),abi.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        obj.join("Cargo.lock"),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| obj.join("target"))
        .join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&obj)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let report = String::from_utf8_lossy(&output.stdout);
        assert!(report.contains("PASS native Rust imports"));
        println!("{profile:?}: {report}");
    }

    // The identical authored declarations and calls must still compile with
    // the established JVM export descriptor, not a bespoke native-only syntax.
    let Some(jdk) = std::env::var_os("YOG_TEST_JDK").or_else(|| std::env::var_os("JAVA_HOME"))
    else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK required"
        );
        return;
    };
    let api =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api/build/libs/yog-java-api.jar");
    assert!(api.is_file(), "Java API jar required");
    let meta = parse_yog_toml("[mod]\nid='native-import-probe'\n[script]\ntarget='jvm'\n").unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    let java = crate::script::jvm::generate(&f.0, &meta, &[], &plan).unwrap();
    let published = java
        .files()
        .iter()
        .map(|file| artifacts::published_input(&f.0, Backend::Java, &file.source_path))
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let javac = PathBuf::from(jdk)
        .join("bin")
        .join(format!("javac{}", std::env::consts::EXE_SUFFIX));
    let build = yog_script_build::JvmCompile {
        javac: &javac,
        release: 17,
        classpath: std::slice::from_ref(&api),
        work: &f.0.join("jvm"),
    };
    yog_script_build::compile_published_jar(&java, &published, &build, &f.0.join("imports.jar"))
        .unwrap();
    println!("PASS same authored Rust import declarations and callers compile to JVM");
}

#[yog_api::yog_export]
struct ProjectImportReply {
    #[data(rename = "wire_amount")]
    amount: u64,
}

yog_api::import! {
    from "project-import-probe" {
        pub fn info(key: String) -> std::result::Result<Option<ProjectImportReply>, String>;
    }
}

#[test]
fn manifest_imports_generate_native_adapter_and_editor_declarations() {
    let fixture = Fixture::new();
    let snapshot = project_import_probe::__yog_import_metadata();
    let metadata = fixture.0.join("probe.ydata");
    fs::write(&metadata, yog_data::to_bytes(&snapshot)).unwrap();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let config = format!(
        "{CONFIG}\n[dev]\nyog_api_path={:?}\n[[script.imports]]\nmetadata='probe.ydata'\naddress='project-import-probe:info'\nclass='ProbeImports'\n",
        api.to_string_lossy()
    );
    fs::write(fixture.0.join("yog.toml"), &config).unwrap();
    let caller = r#"
mod Caller {
    public static u64 Read(string key) {
        let reply = ProbeImports.Info(key);
        if (reply == null) { return 1u64; }
        if (reply.IsErr()) { return 2u64; }
        let entry: ProjectImportReply? = reply.Unwrap();
        if (entry == null) { return 3u64; }
        return entry.Amount;
    }
}
"#;
    fs::write(fixture.0.join("src/CellState.ys"), caller).unwrap();
    let analysis = yog_script_analyzer::script::ScriptProject::read(&fixture.0).check(
        "src/CellState.ys",
        caller,
        None,
    );
    assert!(
        !analysis.iter().any(yog_data::Diagnostic::is_error),
        "{analysis:?}"
    );
    fixture.generate(&config).unwrap();
    let emitted =
        fs::read_to_string(fixture.0.join(yog_ids::project::SCRIPT_NATIVE).join(SOURCE)).unwrap();
    assert!(emitted.contains("call_export_record_result"));
    assert!(emitted.contains("wire_amount"));
    let imports = yog_script_build::native::ProjectImports::read_manifest(&fixture.0).unwrap();
    let editor_sources = imports.editor_sources();
    assert_eq!(editor_sources.len(), 2);
    for (name, source) in &editor_sources {
        assert_eq!(fs::read_to_string(fixture.0.join(name)).unwrap(), *source);
    }
    let meta = parse_yog_toml(&config).unwrap();
    let plan = TargetPlan::read(&fixture.0, &meta).unwrap();
    assert_eq!(
        plan.jvm_sources(&fixture.0)
            .unwrap()
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        [
            "src/Ui.ys",
            "obj/script-generated/imports/ProbeImports.g.ys",
            "obj/script-generated/imports/ProjectImportReply.g.ys"
        ]
    );
    // Text snapshots are equivalent; malformed or escaped paths are rejected.
    fs::write(&metadata, yog_data::to_text(&snapshot)).unwrap();
    fixture.generate(&config).unwrap();
    for invalid in ["../probe.ydata", "/probe.ydata", "missing.ydata"] {
        assert!(
            fixture
                .generate(&config.replace("probe.ydata", invalid))
                .is_err()
        );
    }
    assert!(fixture.generate(&format!("{config}\n[[script.imports]]\nmetadata='probe.ydata'\naddress='project-import-probe:info'\nclass='ProbeImports'\n")).is_err());
    #[cfg(unix)]
    {
        let outside = Fixture::new();
        let outside_metadata = outside.0.join("outside.ydata");
        fs::write(&outside_metadata, yog_data::to_bytes(&snapshot)).unwrap();
        std::os::unix::fs::symlink(&outside_metadata, fixture.0.join("escape.ydata")).unwrap();
        assert!(
            fixture
                .generate(&config.replace("probe.ydata", "escape.ydata"))
                .is_err()
        );
    }
    let no_native = config.replace("'src/CellState.ys'='rust'", "'src/CellState.ys'='jvm'");
    assert!(matches!(
        fixture.generate(&no_native).unwrap(),
        NativeUnit::Absent
    ));
    let meta = parse_yog_toml(&no_native).unwrap();
    let plan = TargetPlan::read(&fixture.0, &meta).unwrap();
    crate::script::check_project(&fixture.0, &[], &plan).unwrap();
    let generated = crate::script::jvm::generate(&fixture.0, &meta, &[], &plan).unwrap();
    assert!(generated.files().iter().any(|file| {
        file.class.source.contains("YogExportValue.record")
            && file.class.source.contains("wire_amount")
    }));
    fs::write(&metadata, "not a metadata snapshot").unwrap();
    assert!(fixture.generate(&config).is_err());
    // The editor must not trust the old generated declaration after corruption.
    let broken = yog_script_analyzer::script::ScriptProject::read(&fixture.0).check(
        "src/CellState.ys",
        caller,
        None,
    );
    assert!(broken.iter().any(yog_data::Diagnostic::is_error));
    // Removing the selection cleans its generated declarations, not other files.
    fs::write(fixture.0.join("src/CellState.ys"), CELL).unwrap();
    fixture.generate(CONFIG).unwrap();
    for (name, _) in &editor_sources {
        assert!(!fixture.0.join(name).exists());
    }
    assert!(metadata.exists());
}

#[yog_api::yog_export]
struct BorrowedPoint {
    #[data(rename = "world-id")]
    world: String,
    x: i32,
}
#[yog_api::yog_export]
struct BorrowedEnvelope {
    point: BorrowedPoint,
    sequence: u64,
}
yog_api::import! {
    from "borrow-probe" {
        pub fn nested(value: BorrowedEnvelope, marker: String, mode: u8) -> std::result::Result<Option<BorrowedEnvelope>, String>;
        pub fn forward(value: BorrowedEnvelope) -> std::result::Result<Option<BorrowedEnvelope>, String>;
    }
}

#[test]
fn verified_import_borrows_request_text_and_owns_nested_reply() {
    use yog_script_build::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = borrow_probe::__yog_import_metadata();
    let program = r#"mod Caller {
        public static i32 Read(string world, i32 x, u64 sequence, u8 mode) {
            let point = new BorrowedPoint(world, x);
            let value = new BorrowedEnvelope(point, sequence);
            if (value.Point.World != world || point.X != x) { return 5; }
            return Boundary.Check(value, mode);
        }
    }"#;
    let boundary = r#"mod Boundary {
        public static i32 Check(in BorrowedEnvelope value, u8 mode) {
            return CheckCore(in value, mode);
        }
        private static i32 CheckCore(in BorrowedEnvelope value, u8 mode) {
            let reply = Imports.Nested(value, value.Point.World, mode);
            let forwarded = Imports.Forward(value);
            if (forwarded == null || forwarded.IsErr()) { return 5; }
            let copy = forwarded.Unwrap();
            if (copy == null || copy.Point.World != value.Point.World || copy.Point.X != value.Point.X || copy.Sequence != value.Sequence) { return 5; }
            if (reply == null) { return 4; }
            if (reply.IsErr()) { return 2; }
            let entry = reply.Unwrap();
            if (entry == null) { return 1; }
            if (entry.Point.World != value.Point.World || entry.Point.X != value.Point.X || entry.Sequence != value.Sequence) { return 3; }
            return 0;
        }
    }"#;

    let output = lower_project_with_imports(
        &[
            NativeSource {
                name: "Caller.ys",
                text: program,
            },
            NativeSource {
                name: "Boundary.ys",
                text: boundary,
            },
        ],
        &["borrow-probe:nested", "borrow-probe:forward"].map(|address| NativeImportSpec {
            metadata: &metadata,
            address,
            class_name: "Imports",
            optional_transport: true,
        }),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output.code.matches("::std::borrow::Cow::Borrowed(").count(),
        5
    );
    assert!(!output.code.contains(".to_owned()"));
    assert!(!output.code.contains(".clone()"));
    let f = Fixture::new();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let host = include_str!("native_tests/event_probe_host.rs.txt")
        .replace("    call,\n", "    call: import_call,\n");
    fs::write(
        f.0.join("src/main.rs"),
        format!(
            "{}\n{host}\n{}",
            output.code,
            include_str!("native_tests/verified_borrow_probe.rs.txt")
        ),
    )
    .unwrap();
    fs::write(f.0.join(MANIFEST), format!("[package]\nname='verified-borrow-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n", api.to_string_lossy(), abi.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        f.0.join("Cargo.lock"),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| f.0.join("target"))
        .join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let result = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&f.0)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        let report = String::from_utf8_lossy(&result.stdout);
        assert!(
            report.contains("PASS 150 paired exact native borrowed requests and owned replies")
        );
        println!("{profile:?}: {report}");
    }
}

#[yog_api::yog_export]
#[data(tag = "case")]
enum TaggedProbeChoice {
    Idle,
    #[data(rename = "signal-v2")]
    Signal {
        #[data(rename = "ch")]
        channels: u16,
        label: String,
    },
    Position(BorrowedPoint),
    Level(u8),
    Items(Vec<u64>),
    TextItems(Vec<String>),
}
#[yog_api::yog_export]
struct TaggedProbeEntry {
    name: String,
    choice: TaggedProbeChoice,
}
#[yog_api::yog_export]
enum TaggedProbeMode {
    First,
    Second,
}
#[yog_api::yog_export]
struct TaggedProbeChoiceSet {
    choices: Vec<TaggedProbeChoice>,
}
#[yog_api::yog_export]
struct TaggedProbeBatch {
    entries: Vec<TaggedProbeEntry>,
    choices: Vec<TaggedProbeChoice>,
    modes: Vec<TaggedProbeMode>,
    filter: Option<TaggedProbeChoiceSet>,
    point: Option<BorrowedPoint>,
}
yog_api::import! {
    from "tagged-probe" {
        pub fn choice(value: TaggedProbeChoice) -> std::result::Result<u64, String>;
        pub fn echo_choice(value: TaggedProbeChoice) -> std::result::Result<TaggedProbeChoice, String>;
        pub fn batch(value: TaggedProbeBatch) -> std::result::Result<u64, String>;
    }
}

#[test]
fn verified_tagged_enum_provider_roundtrip() {
    use yog_script_build::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = tagged_probe::__yog_import_metadata();
    let output = lower_project_with_imports(
        &[NativeSource {
            name: "Caller.ys",
            text: r#"using System.Collections.Generic;
mod Caller {
    public static u64 Run(string name, u64 sequence) {
        let signalValue = Imports.EchoChoice(TaggedProbeChoice.Signal(65535u16, name)).Unwrap();
        let signal = Imports.Choice(move signalValue).Unwrap();
        let pointValue = Imports.EchoChoice(TaggedProbeChoice.Position(new BorrowedPoint(name, -17))).Unwrap();
        let point = Imports.Choice(move pointValue).Unwrap();
        let numericValue = Imports.EchoChoice(TaggedProbeChoice.Level(255u8)).Unwrap();
        let numeric = Imports.Choice(move numericValue).Unwrap();
        let emptyValue = Imports.EchoChoice(TaggedProbeChoice.Idle).Unwrap();
        let empty = Imports.Choice(move emptyValue).Unwrap();
        let mut items = new List<u64>();
        items.Add(sequence);
        let collectionValue = Imports.EchoChoice(TaggedProbeChoice.Items(move items)).Unwrap();
        let collection = Imports.Choice(move collectionValue).Unwrap();
        let mut texts = new List<string>();
        texts.Add(name);
        texts.Insert(0, "@literal");
        let textValue = Imports.EchoChoice(TaggedProbeChoice.TextItems(move texts)).Unwrap();
        let textCount = Imports.Choice(move textValue).Unwrap();
        let mut entries = new List<TaggedProbeEntry>();
        entries.Add(new TaggedProbeEntry(name, TaggedProbeChoice.Level(255u8)));
        entries.Add(new TaggedProbeEntry("@literal", TaggedProbeChoice.Signal(65535u16, name)));
        let mut choices = new List<TaggedProbeChoice>();
        choices.Add(TaggedProbeChoice.Idle);
        choices.Add(TaggedProbeChoice.Position(new BorrowedPoint(name, -17)));
        choices.Add(TaggedProbeChoice.Signal(65535u16, name));
        let mut modes = new List<TaggedProbeMode>();
        modes.Add(TaggedProbeMode.Second);
        modes.Add(TaggedProbeMode.First);
        let mut filtered = new List<TaggedProbeChoice>();
        filtered.Add(TaggedProbeChoice.Level(255u8));
        let count = Imports.Batch(new TaggedProbeBatch(move entries, move choices, move modes, new TaggedProbeChoiceSet(move filtered), new BorrowedPoint(name, -17))).Unwrap();
        let noEntries = new List<TaggedProbeEntry>();
        let noChoices = new List<TaggedProbeChoice>();
        let noModes = new List<TaggedProbeMode>();
        let none = Imports.Batch(new TaggedProbeBatch(move noEntries, move noChoices, move noModes, null, null)).Unwrap();
        return signal + point + numeric + empty + collection + textCount + count + none;
    }
}
"#,
        }],
        &["tagged-probe:choice","tagged-probe:echo_choice","tagged-probe:batch"].map(|address| NativeImportSpec {
            metadata: &metadata,
            address,
            class_name: "Imports",
            optional_transport: false,
        }),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!output.code.contains(".clone()"));
    let f = Fixture::new();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let host = include_str!("native_tests/event_probe_host.rs.txt")
        .replace("    call,\n", "    call: import_call,\n");
    fs::write(
        f.0.join("src/main.rs"),
        format!(
            "{}\n{host}\n{}",
            output.code,
            include_str!("native_tests/verified_tagged_enum_probe.rs.txt")
        ),
    )
    .unwrap();
    fs::write(f.0.join(MANIFEST),format!("[package]\nname='verified-tagged-enum-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n", api.to_string_lossy(),abi.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        f.0.join("Cargo.lock"),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| f.0.join("target"))
        .join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let result = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&f.0)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        let report = String::from_utf8_lossy(&result.stdout);
        assert!(report.contains("PASS 420 exact tagged enum and nested record provider calls"));
        println!("{profile:?}: {report}");
    }
}

#[yog_api::yog_export]
fn tagged_jvm_echo(value: TaggedProbeChoice) -> Result<TaggedProbeChoice, String> {
    Ok(value)
}

#[yog_api::yog_export]
fn tagged_jvm_count(value: TaggedProbeChoice) -> Result<u64, String> {
    Ok(match value {
        TaggedProbeChoice::Idle => 1,
        TaggedProbeChoice::Signal { channels, label } => {
            assert_eq!(channels, 65535);
            label.len() as u64
        }
        TaggedProbeChoice::Position(point) => {
            assert_eq!(point.x, -17);
            point.world.len() as u64
        }
        TaggedProbeChoice::Level(level) => u64::from(level),
        TaggedProbeChoice::Items(items) => {
            assert_eq!(items.len(), 1);
            items[0] & 15
        }
        TaggedProbeChoice::TextItems(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(items[0], "@literal");
            items[1].len() as u64
        }
    })
}

#[test]
fn jvm_project_generates_tagged_dependency_imports() {
    let fixture = Fixture::new();
    let config = "[mod]\nid='jvm-tagged-probe'\n[script]\ntarget='jvm'\n";
    fs::write(fixture.0.join("yog.toml"), config).unwrap();
    fs::remove_file(fixture.0.join("src/CellState.ys")).unwrap();
    let caller = r#"using System.Collections.Generic;
public static class Ui {
    private static bool Check(TaggedProbeChoice value) {
        let reply = TaggedProbe.EchoChoice(move value);
        if (reply == null || reply.IsErr()) { return false; }
        let count = TaggedProbe.Choice(reply.Unwrap());
        return count != null && !count.IsErr();
    }

    public static bool Run(string key, u64 sequence) {
        let mut items = new List<u64>();
        items.Add(sequence);
        let mut texts = new List<string>();
        texts.Add(key);
        texts.Insert(0, "@literal");
        return Check(TaggedProbeChoice.Signal(65535u16, key))
            && Check(TaggedProbeChoice.Position(new BorrowedPoint(key, -17)))
            && Check(TaggedProbeChoice.Level(255u8))
            && Check(TaggedProbeChoice.Idle)
            && Check(TaggedProbeChoice.Items(move items))
            && Check(TaggedProbeChoice.TextItems(move texts));
    }
}
"#;
    fs::write(fixture.0.join("src/Ui.ys"), caller).unwrap();
    let meta = parse_yog_toml(config).unwrap();
    let mut plan = TargetPlan::read(&fixture.0, &meta).unwrap();
    plan.imports
        .add_dependency("tagged-probe", &tagged_probe::__yog_import_metadata())
        .unwrap();
    assert!(matches!(
        generate(&fixture.0, &meta, &plan).unwrap(),
        NativeUnit::Absent
    ));
    let snapshot = plan.jvm_snapshot(&fixture.0).unwrap();
    let result = yog_script_build::generate_java_with_imports(
        &snapshot.sources,
        &yog_script_build::JvmProject {
            package: "yogscript.jvm_tagged_probe",
            mod_id: "jvm-tagged-probe",
            to_server: false,
            files: None,
            content: &[],
        },
        &snapshot.records,
        &snapshot.enums,
    );
    if let Err(errors) = &result {
        panic!("{errors:#?}\n{:#?}", snapshot.sources);
    }
    crate::script::check_project(&fixture.0, &[], &plan).unwrap();
    let generated = crate::script::jvm::generate(&fixture.0, &meta, &[], &plan).unwrap();
    let imports = generated
        .files()
        .iter()
        .find(|f| f.source_path.ends_with("TaggedProbe.g.ys"))
        .unwrap();
    for token in [
        "YogExportValue.enumeration(",
        "signal-v2",
        "world-id",
        "recordCase(",
        "namedCase(",
    ] {
        assert!(
            imports.class.source.contains(token),
            "missing {token}: {}",
            imports.class.source
        );
    }
    let Some(jdk) = std::env::var_os("YOG_TEST_JDK").or_else(|| std::env::var_os("JAVA_HOME"))
    else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK required"
        );
        return;
    };
    let api =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api/build/libs/yog-java-api.jar");
    if !api.is_file() {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "Java API jar required"
        );
        return;
    }
    let published = generated
        .files()
        .iter()
        .map(|file| artifacts::published_input(&fixture.0, Backend::Java, &file.source_path))
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let javac = PathBuf::from(jdk)
        .join("bin")
        .join(format!("javac{}", std::env::consts::EXE_SUFFIX));
    let build = yog_script_build::JvmCompile {
        javac: &javac,
        release: 17,
        classpath: std::slice::from_ref(&api),
        work: &fixture.0.join("jvm"),
    };
    yog_script_build::compile_published_jar(
        &generated,
        &published,
        &build,
        &fixture.0.join("imports.jar"),
    )
    .unwrap();
    println!("PASS exact tagged provider metadata -> generated JVM imports -> javac");
    // Real Rust ABI handlers serve every frame. In the generated JVM source
    // replace only the JNI transport with a transcript-checking test transport.
    use yog_api::Message;
    let registry = yog_api::__yog_export_registry().lock();
    let serve = |name: &str, bytes: &[u8]| {
        let entry = registry.iter().find(|entry| entry.name == name).unwrap();
        let mut reply = Vec::new();
        let status = unsafe {
            (entry.handler)(
                std::ptr::null_mut(),
                yog_api::YogBytes::new(bytes),
                &yog_api::YogReply::to_vec(&mut reply),
            )
        };
        assert_eq!(status, 0);
        reply
    };
    let hex = |bytes: &[u8]| -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for byte in bytes {
            write!(out, "{byte:02x}").unwrap();
        }
        out
    };
    let mut frames = String::new();
    for key in ["", "hello", "@texture:foo", "@@literal", "世界🌍", "a\0b"] {
        for sequence in [0, 1, 1 << 63, u64::MAX - 1, u64::MAX] {
            for value in [
                TaggedProbeChoice::Signal {
                    channels: 65535,
                    label: key.into(),
                },
                TaggedProbeChoice::Position(BorrowedPoint {
                    world: key.into(),
                    x: -17,
                }),
                TaggedProbeChoice::Level(255),
                TaggedProbeChoice::Idle,
                TaggedProbeChoice::Items(vec![sequence]),
                TaggedProbeChoice::TextItems(vec!["@literal".into(), key.into()]),
            ] {
                let request = value.to_bytes();
                for (address, handler) in [
                    ("tagged-probe:echo_choice", "tagged_jvm_echo"),
                    ("tagged-probe:choice", "tagged_jvm_count"),
                ] {
                    use std::fmt::Write as _;
                    writeln!(
                        frames,
                        "{address} {} {}",
                        hex(&request),
                        hex(&serve(handler, &request))
                    )
                    .unwrap();
                }
            }
        }
    }
    drop(registry);
    let work = fixture.0.join("parity");
    fs::create_dir_all(&work).unwrap();
    let input = work.join("frames.txt");
    fs::write(&input, frames).unwrap();
    let probe = work.join("TaggedEnumProbe.java");
    fs::write(
        &probe,
        include_str!("native_tests/verified_tagged_enum_jvm_probe.java.txt"),
    )
    .unwrap();
    let mut files = vec![probe];
    for file in generated.files() {
        let path = work.join(format!("{}.java", file.class.name));
        let source = if file.source_path.ends_with("TaggedProbe.g.ys") {
            file.class.source.replace(
                "dev.yog.api.YogExportCalls.tryCall(",
                "dev.yog.api.TaggedEnumProbe.tryCall(",
            )
        } else {
            file.class.source.clone()
        };
        fs::write(&path, source).unwrap();
        files.push(path);
    }
    let compiled = Command::new(&javac)
        .args(["--release", "17", "-cp"])
        .arg(&api)
        .arg("-d")
        .arg(&work)
        .args(&files)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let java = javac.with_file_name(format!("java{}", std::env::consts::EXE_SUFFIX));
    let classpath = std::env::join_paths([work.as_path(), api.as_path()]).unwrap();
    let run = Command::new(java)
        .arg("-cp")
        .arg(classpath)
        .arg("dev.yog.api.TaggedEnumProbe")
        .arg(input)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "PASS 12 malformed enum contracts and nested list roundtrip\nPASS 360 generated JVM calls with actual Rust provider frames"
    );
    println!("{}", String::from_utf8_lossy(&run.stdout));
}

#[yog_api::yog_export]
#[derive(Clone, Copy, PartialEq, Eq)]
enum EnumMode {
    Standby,
    #[data(rename = "wire-active")]
    Active,
}

#[yog_api::yog_export]
struct EnumEntry {
    mode: EnumMode,
    amount: u64,
}

#[yog_api::yog_export]
struct RootListEntry {
    label: String,
    amount: u64,
}
#[yog_api::yog_export]
struct RecordListPayload {
    entries: Vec<RootListEntry>,
}

#[yog_api::yog_export]
struct TupleListPayload {
    values: Vec<(u8, (u16, bool), String, u64)>,
}
yog_api::import! {
    from "root-list-probe" {
        pub fn enum_echo(value: EnumMode) -> std::result::Result<EnumMode, String>;
        pub fn enum_entries(mode: u8, value: EnumEntry) -> std::result::Result<Vec<EnumEntry>, String>;
        pub fn nullable_i8(value: Option<i8>) -> std::result::Result<i32, String>;
        pub fn nullable_i16(value: Option<i16>) -> std::result::Result<i32, String>;
        pub fn nullable_i32(value: Option<i32>) -> std::result::Result<i32, String>;
        pub fn nullable_i64(value: Option<i64>) -> std::result::Result<i32, String>;
        pub fn nullable_u8(value: Option<u8>) -> std::result::Result<i32, String>;
        pub fn nullable_u16(value: Option<u16>) -> std::result::Result<i32, String>;
        pub fn nullable_u32(value: Option<u32>) -> std::result::Result<i32, String>;
        pub fn nullable_u64(value: Option<u64>) -> std::result::Result<i32, String>;
        pub fn nullable_f32(value: Option<f32>) -> std::result::Result<i32, String>;
        pub fn nullable_f64(value: Option<f64>) -> std::result::Result<i32, String>;
        pub fn nullable_bool(value: Option<bool>) -> std::result::Result<i32, String>;
        pub fn tuple_pair(value: (u8, u64)) -> std::result::Result<u64, String>;
        pub fn lend_tuples(values: Vec<(u8, (u16, bool), String, u64)>, label: String) -> std::result::Result<u64, String>;
        pub fn lend_records(entries: Vec<RootListEntry>, label: String) -> std::result::Result<u64, String>;
        pub fn record_payload(payload: RecordListPayload, label: String) -> std::result::Result<u64, String>;
        pub fn tuple_payload(payload: TupleListPayload, label: String) -> std::result::Result<u64, String>;
        pub fn tuple_nested(value: (String, (u16, bool), Option<u64>, RootListEntry), marker: String) -> std::result::Result<u64, String>;
        pub fn tuple_reply(mode: u8, value: u64, label: String) -> std::result::Result<Option<(u64, Vec<(u16, bool)>, RootListEntry)>, String>;
        pub fn tuple_reply_four(value: u64, marker: String, sequence: Option<u64>) -> std::result::Result<(u8, (String, bool), Option<u64>, Vec<u16>), String>;
        pub fn nullable_levels(value: Option<Vec<u16>>) -> std::result::Result<u64, String>;
        pub fn nullable_entries(entries: Option<Vec<Vec<RootListEntry>>>, label: String) -> std::result::Result<u64, String>;
        pub fn optional_text(value: Option<String>) -> std::result::Result<u64, String>;
        pub fn optional_value(value: Option<u64>) -> std::result::Result<u64, String>;
        pub fn optional_pair(value: Option<u64>, flag: Option<bool>) -> std::result::Result<u64, String>;
        pub fn levels(mode: u8) -> std::result::Result<Vec<u16>, String>;
        pub fn forward_levels(levels: Vec<u16>) -> std::result::Result<u64, String>;
        pub fn lend_i8(values: Vec<i8>) -> std::result::Result<i32, String>;
        pub fn lend_i16(values: Vec<i16>) -> std::result::Result<i32, String>;
        pub fn lend_i32(values: Vec<i32>) -> std::result::Result<i32, String>;
        pub fn lend_i64(values: Vec<i64>) -> std::result::Result<i32, String>;
        pub fn lend_u8(values: Vec<u8>) -> std::result::Result<i32, String>;
        pub fn lend_u32(values: Vec<u32>) -> std::result::Result<i32, String>;
        pub fn lend_u64(values: Vec<u64>) -> std::result::Result<i32, String>;
        pub fn lend_f32(values: Vec<f32>) -> std::result::Result<i32, String>;
        pub fn lend_f64(values: Vec<f64>) -> std::result::Result<i32, String>;
        pub fn lend_bool(values: Vec<bool>) -> std::result::Result<i32, String>;
        pub fn forward_entries(entries: Vec<Vec<RootListEntry>>, label: String) -> std::result::Result<u64, String>;
        pub fn entries(mode: u8, value: u64, label: String) -> std::result::Result<Option<Vec<Vec<RootListEntry>>>, String>;
    }
}

#[test]
fn verified_root_list_provider_roundtrip() {
    use yog_script_build::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = root_list_probe::__yog_import_metadata();
    let program = r#"using System.Collections.Generic;
mod Caller {
    public static bool AuthoredRecords(string label) {
        let mut entries = new List<RootListEntry>();
        let empty = Imports.LendRecords(in entries, label);
        if (empty.IsErr() || empty.Unwrap() != 0u64) { return false; }
        entries.Add(new RootListEntry(label, 18446744073709551615u64));
        entries.Insert(0, new RootListEntry("单位🌍", 0u64));
        let direct = Imports.LendRecords(in entries, label);
        if (direct.IsErr() || direct.Unwrap() != 18446744073709551615u64) { return false; }
        let payload = new RecordListPayload(move entries);
        let one = Imports.RecordPayload(payload, label);
        let two = Imports.RecordPayload(payload, label);
        return !one.IsErr() && !two.IsErr() &&
            one.Unwrap() == 18446744073709551615u64 && two.Unwrap() == one.Unwrap();
    }
    public static bool EnumRoundtrip(u8 mode) {
        let standby = Imports.EnumEcho(EnumMode.Standby);
        let reply = Imports.EnumEcho(EnumMode.Active);
        if (standby.IsErr()) { return false; }
        let idle = standby.Unwrap();
        if (idle != EnumMode.Standby) { return false; }
        if (reply.IsErr()) { return false; }
        let value = reply.Unwrap();
        if (value != EnumMode.Active) { return false; }
        let nested = Imports.EnumEntries(mode, new EnumEntry(value, 18446744073709551615u64));
        if (nested == null) { return mode == 3u8 || mode == 4u8; }
        if (nested.IsErr()) { return mode == 2u8; }
        let entries = nested.Unwrap();
        if (entries.Count == 0) { return mode == 1u8; }
        return mode == 0u8 && entries.Count == 2 && entries[0].Mode == value &&
            entries[0].Amount == 18446744073709551615u64 && entries[1].Mode == EnumMode.Active;
    }
    private static string? TextSource(bool present) {
        if (present) { return ""; }
        return null;
    }
    public static u64 OptionalText(bool present, string text) {
        let value = TextSource(present);
        let first = Imports.OptionalText(value);
        let second = Imports.OptionalText(value);
        let third = Imports.OptionalText(TextSource(present));
        let fourth = Imports.OptionalText(text);
        let fifth = Imports.OptionalText(null);
        if (first.IsErr() || second.IsErr() || third.IsErr() || fourth.IsErr() || fifth.IsErr()) { return 100u64; }
        return first.Unwrap() + second.Unwrap() + third.Unwrap() + fourth.Unwrap() + fifth.Unwrap();
    }
    public static u64 Optionals(u64? value, bool? flag) {
        let single = Imports.OptionalValue(value);
        let pair = Imports.OptionalPair(value, flag);
        let missing = Imports.OptionalPair(null, null);
        let zero = Imports.OptionalPair(0u64, false);
        if (single.IsErr() || pair.IsErr() || missing.IsErr() || missing.Unwrap() != 0u64
            || zero.IsErr() || zero.Unwrap() != 3u64) { return 7u64; }
        return single.Unwrap() + pair.Unwrap();
    }
    public static u64 AuthoredTuples(string label, u64 value) {
        let mut values = new List<(u8, (u16, bool), string, u64)>();
        let empty = Imports.LendTuples(in values, label);
        if (empty.IsErr() || empty.Unwrap() != 0u64) { return 7u64; }
        values.Add((255u8, (65535u16, true), label, value));
        let first = Imports.LendTuples(in values, label);
        if (first.IsErr() || first.Unwrap() != value) { return 7u64; }
        let payload = new TupleListPayload(move values);
        let second = Imports.TuplePayload(payload, label);
        let third = Imports.TuplePayload(payload, label);
        if (second.IsErr() || third.IsErr() || second.Unwrap() != value) { return 7u64; }
        return third.Unwrap();
    }
    public static u64 TuplePair(u8 tag, u64 value) {
        let reply = Imports.TuplePair((tag, value));
        return reply.IsErr() ? 7u64 : reply.Unwrap();
    }
    public static u64 TupleNested(string label, u64 value, u16 level, bool active, u64? sequence) {
        let reply = Imports.TupleNested((label, (level, active), sequence, new RootListEntry(label, value)), label);
        return reply.IsErr() ? 7u64 : reply.Unwrap();
    }
    public static u64 TupleReply(u8 mode, u64 value, string label) {
        let reply = Imports.TupleReply(mode, value, label);
        if (reply == null) { return 4u64; }
        if (reply.IsErr()) { return 3u64; }
        let result = reply.Unwrap();
        if (result == null) { return 2u64; }
        if (result.Item2.Count == 0) { return 1u64; }
        if (result.Item1 != value || result.Item2.Count != 2 || result.Item2[0].Item1 != 0u16 ||
            result.Item2[0].Item2 || result.Item2[1].Item1 != 65535u16 || !result.Item2[1].Item2 ||
            result.Item3.Label != label) { return 5u64; }
        return result.Item3.Amount;
    }
    public static u64 TupleReplyFour(u64 value, string marker, u64? sequence) {
        let reply = Imports.TupleReplyFour(value, marker, sequence);
        if (reply.IsErr()) { return 7u64; }
        let result = reply.Unwrap();
        let optional = result.Item3;
        if (result.Item1 != 255u8 || result.Item2.Item1 != marker ||
            !result.Item2.Item2 || result.Item4.Count != 1 || result.Item4[0] != 65535u16) { return 8u64; }
        return optional ?? 0u64;
    }
    public static u64 OptionalList(u16 value) {
        let mut authored = new List<u16>();
        let absent = Imports.NullableLevels(null);
        let empty = Imports.NullableLevels(in authored);
        authored.Add(value);
        let present = Imports.NullableLevels(in authored);
        authored.Add(65535u16);
        let repeated = Imports.NullableLevels(in authored);
        if (absent.IsErr() || absent.Unwrap() != 0u64 || empty.IsErr() || empty.Unwrap() != 1u64 ||
            present.IsErr() || present.Unwrap() != 1u64 + (u64)value || repeated.IsErr() || authored.Count != 2) { return 7u64; }
        return repeated.Unwrap();
    }
    public static u64 OptionalEntries(u8 mode, u64 value, string label) {
        let reply = Imports.Entries(mode,value,label);
        if (reply == null) { return 4u64; }
        if (reply.IsErr()) { return 3u64; }
        let entries: List<List<RootListEntry>>? = reply.Unwrap();
        let forwarded = Imports.NullableEntries(in entries,label);
        if (forwarded.IsErr()) { return 6u64; }
        let actual = forwarded.Unwrap();
        if (entries == null) { return actual == 2u64 ? 2u64 : 6u64; }
        if (entries.Count == 0) { return actual == 1u64 ? 1u64 : 6u64; }
        return actual == value && entries[0][1].Amount == actual ? actual : 6u64;
    }
    public static u16 Levels(u8 mode, i32 index) {
        let reply = Imports.Levels(mode);
        if (reply.IsErr()) { return 7u16; }
        let levels: List<u16> = reply.Unwrap();
        if (index >= levels.Count) { return 8u16; }
        return levels[index];
    }
    public static u64 Forward(u8 mode) {
        let reply = Imports.Levels(mode);
        if (reply.IsErr()) { return 7u64; }
        let levels: List<u16> = reply.Unwrap();
        let forwarded = Imports.ForwardLevels(in levels);
        if (forwarded.IsErr()) { return 9u64; }
        return forwarded.Unwrap();
    }
    public static u64 Authored(u16 value) {
        let mut authored = new List<u16>();
        let empty = Imports.ForwardLevels(in authored);
        if (empty.IsErr() || empty.Unwrap() != 0u64) { return 7u64; }
        authored.Add(value);
        let first = Imports.ForwardLevels(in authored);
        if (first.IsErr() || first.Unwrap() != (u64)value) { return 8u64; }
        authored.Add(65535u16);
        let second = Imports.ForwardLevels(in authored);
        if (second.IsErr() || authored.Count != 2 || authored[0] != value) { return 9u64; }
        return second.Unwrap();
    }
    public static u64 Entries(u8 mode, u64 value, string label) {
        let reply = Imports.Entries(mode,value,label);
        if (reply == null) { return 4u64; }
        if (reply.IsErr()) { return 3u64; }
        let entries: List<List<RootListEntry>>? = reply.Unwrap();
        if (entries == null) { return 2u64; }
        let forwarded = Imports.ForwardEntries(in entries, label);
        if (forwarded.IsErr()) { return 6u64; }
        let forwardedAmount = forwarded.Unwrap();
        if (entries.Count == 0) { return forwardedAmount == 0u64 ? 1u64 : 6u64; }
        if (entries[0].Count != 2 || entries[0][1].Label != label) { return 5u64; }
        return entries[0][1].Amount == forwardedAmount ? forwardedAmount : 6u64;
    }
"#;
    let types = [
        "i8", "i16", "i32", "i64", "u8", "u32", "u64", "f32", "f64", "bool",
    ];
    let mut program = program.to_owned();
    for ty in types {
        let mut method = ty.to_owned();
        method.get_mut(0..1).unwrap().make_ascii_uppercase();
        program.push_str(&format!(
            r#"
    public static i32 Lend{method}({ty} first, {ty} second) {{
        let mut authored = new List<{ty}>();
        let empty = Imports.Lend{method}(in authored);
        if (empty.IsErr() || empty.Unwrap() != 0) {{ return -1; }}
        authored.Add(first);
        let one = Imports.Lend{method}(in authored);
        if (one.IsErr() || one.Unwrap() != 1) {{ return -2; }}
        authored.Add(second);
        let two = Imports.Lend{method}(in authored);
        if (two.IsErr() || authored.Count != 2) {{ return -3; }}
        return two.Unwrap();
    }}
"#
        ));
    }
    for ty in [
        "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool",
    ] {
        let mut method = ty.to_owned();
        method.get_mut(0..1).unwrap().make_ascii_uppercase();
        program.push_str(&format!(
            r#"
    public static i32 Nullable{method}({ty}? value) {{
        let reply = Imports.Nullable{method}(value);
        let missing = Imports.Nullable{method}(null);
        if (reply.IsErr() || missing.IsErr() || missing.Unwrap() != 0) {{ return -1; }}
        return reply.Unwrap();
    }}
"#
        ));
    }
    program.push('}');
    let mut addresses: Vec<_> = types
        .iter()
        .map(|ty| format!("root-list-probe:lend_{ty}"))
        .collect();
    addresses.extend(
        [
            "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool",
        ]
        .iter()
        .map(|ty| format!("root-list-probe:nullable_{ty}")),
    );
    let mut specs = vec![
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:lend_records",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:record_payload",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:lend_tuples",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:tuple_payload",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:tuple_pair",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:tuple_nested",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:tuple_reply",
            class_name: "Imports",
            optional_transport: true,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:tuple_reply_four",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:nullable_levels",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:nullable_entries",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:optional_text",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:optional_value",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:optional_pair",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:levels",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:entries",
            class_name: "Imports",
            optional_transport: true,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:forward_levels",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:forward_entries",
            class_name: "Imports",
            optional_transport: false,
        },
    ];
    specs.extend(addresses.iter().map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "Imports",
        optional_transport: false,
    }));
    specs.extend([
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:enum_echo",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "root-list-probe:enum_entries",
            class_name: "Imports",
            optional_transport: true,
        },
    ]);
    let output = lower_project_with_imports(
        &[NativeSource {
            name: "Caller.ys",
            text: &program,
        }],
        &specs,
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(output.code.matches("call_export_list_result").count(), 2);
    assert!(output.code.contains("Cow::Borrowed(&(v_authored)[..])"));
    assert!(!output.code.contains(".clone()"));
    let f = Fixture::new();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let host = include_str!("native_tests/event_probe_host.rs.txt")
        .replace("    call,\n", "    call: import_call,\n");
    fs::write(
        f.0.join("src/main.rs"),
        format!(
            "{}\n{host}\n{}",
            output.code,
            include_str!("native_tests/verified_root_list_probe.rs.txt")
        ),
    )
    .unwrap();
    fs::write(f.0.join(MANIFEST),format!("[package]\nname='verified-root-list-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n", api.to_string_lossy(),abi.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        f.0.join("Cargo.lock"),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| f.0.join("target"))
        .join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let result = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&f.0)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        let report = String::from_utf8_lossy(&result.stdout);
        assert!(report.contains(
            "PASS 942 exact collection, nullable, tuple, record and enum provider calls"
        ));
        println!("{profile:?}: {report}");
    }
}

yog_api::import! {
    from "owner-probe" {
        pub fn open(value: i32) -> yog_api::ObjectLease;
    }
}

#[test]
fn ordinary_native_project_registers_authored_object_owner_routes() {
    use yog_script_build::native::{NativeSource, lower_object_providers};
    let provider = lower_object_providers(
        &[
            NativeSource { name: "ITarget.ys", text: "public interface ITarget { readonly i32 Read(); }" },
            NativeSource { name: "IUse.ys", text: "public interface IUse { i32 Add(in ITarget target, i32 seed); }" },
            NativeSource { name: "Receiver.ys", text: "public sealed class Receiver : IUse { public i32 Add(in ITarget target, i32 seed) => target.Read() + seed; }" },
        ],
        &["Receiver"],
    ).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let mut metadata = owner_probe::__yog_import_metadata();
    metadata.object_interfaces = provider.metadata.object_interfaces;
    metadata.object_templates = provider.metadata.object_templates;
    metadata.object_results = Some(vec![yog_event::bus::ObjectResultContract {
        address: "owner-probe:open".into(),
        identity: "IUse".into(),
        nullable: false,
    }]);
    let f = Fixture::new();
    fs::write(f.0.join("src/CellState.ys"), "public sealed class LocalTarget : ITarget { private i32 value = 5; public readonly i32 Read() => value; }").unwrap();
    fs::write(f.0.join("src/Runner.ys"), "mod Runner { public static i32 Run() { let mut receiver = OwnerProbe.Open(0); let target = new LocalTarget(); return receiver.Add(in target, 2); } }").unwrap();
    let config = format!("{CONFIG}'src/Runner.ys'='rust'\n");
    fs::write(f.0.join("yog.toml"), &config).unwrap();
    let meta = parse_yog_toml(&config).unwrap();
    let mut plan = TargetPlan::read(&f.0, &meta).unwrap();
    plan.imports
        .add_dependency("owner-probe", &metadata)
        .unwrap();
    let unit = generate(&f.0, &meta, &plan).unwrap();
    assert!(matches!(unit, NativeUnit::Registered));
    let obj = f.0.join(yog_ids::project::OBJ);
    let generated = fs::read_to_string(obj.join(CRATE).join(SOURCE)).unwrap();
    assert!(generated.contains("mod __yog_authored_owners"));
    assert!(generated.contains("pub trait YsITarget"));
    assert!(!generated.contains("include!(\"../script-generated/rust/interfaces/"));
    assert!(
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join("rust/src/Runner.g.rs")
            .is_file()
    );
    assert_eq!(
        generated
            .matches("__yog_authored_owners::__yog_register_object_methods(registry)")
            .count(),
        1
    );
    let manifest = fs::read_to_string(obj.join(CRATE).join(MANIFEST)).unwrap();
    assert!(manifest.contains("yog-api"));
    assert_eq!(
        unit.registration(),
        Some("yog_script_native::register(registry);")
    );
}

#[yog_api::yog_export]
struct RootMapEntry {
    #[data(rename = "entry-id")]
    label: String,
    amount: u64,
    flags: Vec<bool>,
}

yog_api::import! {
    from "root-map-probe" {
        pub fn values(key: String) -> std::result::Result<std::collections::HashMap<String, u64>, String>;
        pub fn consume(values: std::collections::HashMap<String, u64>) -> std::result::Result<u64, String>;
        pub fn nested(key: String) -> std::result::Result<std::collections::BTreeMap<String, Vec<u64>>, String>;
        pub fn consume_nested(values: std::collections::BTreeMap<String, Vec<u64>>) -> std::result::Result<u64, String>;
        pub fn records(mode: u8, key: String) -> std::result::Result<Option<std::collections::BTreeMap<String, Vec<RootMapEntry>>>, String>;
        pub fn consume_records(values: Option<std::collections::HashMap<String, Vec<RootMapEntry>>>, key: String) -> std::result::Result<u64, String>;
    }
}

#[test]
fn verified_root_map_provider_roundtrip() {
    use yog_script_build::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = root_map_probe::__yog_import_metadata();
    let specs = [
        "root-map-probe:values",
        "root-map-probe:consume",
        "root-map-probe:nested",
        "root-map-probe:consume_nested",
        "root-map-probe:records",
        "root-map-probe:consume_records",
    ]
    .map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "Imports",
        optional_transport: false,
    });
    let program = r#"using System.Collections.Generic;
mod Caller {
    public static bool Run(string key) {
        let reply = Imports.Values(key);
        if (reply.IsErr()) { return false; }
        let values = reply.Unwrap();
        if (values.Count != 1 || values[key] != 18446744073709551615u64) { return false; }
        let forwarded = Imports.Consume(in values);
        if (forwarded.IsErr() || forwarded.Unwrap() != values[key]) { return false; }
        let mut authored = new Dictionary<string, u64>();
        authored.Add(key, 17u64);
        let sent = Imports.Consume(in authored);
        if (sent.IsErr() || sent.Unwrap() != 17u64) { return false; }
        let nested = Imports.Nested(key);
        if (nested.IsErr()) { return false; }
        let rows = nested.Unwrap();
        if (rows.Count != 1 || rows[key].Count != 2 || rows[key][0] != 0u64 || rows[key][1] != 18446744073709551615u64) { return false; }
        let again = Imports.ConsumeNested(in rows);
        return !again.IsErr() && again.Unwrap() == rows[key][1];
    }
    public static bool RecordMap(u8 mode, string key) {
        let reply = Imports.Records(mode, key);
        if (reply.IsErr()) { return false; }
        let rows: Dictionary<string, List<RootMapEntry>>? = reply.Unwrap();
        let forwarded = Imports.ConsumeRecords(in rows, key);
        if (forwarded.IsErr()) { return false; }
        if (rows == null) { return mode == (u8)0 && forwarded.Unwrap() == 0u64; }
        if (rows.Count == 0) { return mode == (u8)1 && forwarded.Unwrap() == 1u64; }
        return mode == (u8)2 && rows[key].Count == 1 && rows[key][0].Label == key &&
            rows[key][0].Flags.Count == 2 && rows[key][0].Flags[0] && !rows[key][0].Flags[1] &&
            rows[key][0].Amount == forwarded.Unwrap() && forwarded.Unwrap() == 18446744073709551615u64;
    }
}
"#;
    let output = lower_project_with_imports(
        &[NativeSource {
            name: "Caller.ys",
            text: program,
        }],
        &specs,
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!output.code.contains(".clone()"));
    let f = Fixture::new();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    let abi = api.join("../yog-abi").canonicalize().unwrap();
    let host = include_str!("native_tests/event_probe_host.rs.txt")
        .replace("    call,\n", "    call: import_call,\n");
    fs::write(
        f.0.join("src/main.rs"),
        format!(
            "{}\n{host}\n{}",
            output.code,
            include_str!("native_tests/verified_root_map_probe.rs.txt")
        ),
    )
    .unwrap();
    fs::write(f.0.join(MANIFEST),format!("[package]\nname='verified-root-map-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n", api.to_string_lossy(),abi.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        f.0.join("Cargo.lock"),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| f.0.join("target"))
        .join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let run = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&f.0)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        let report = String::from_utf8_lossy(&run.stdout);
        assert!(report.contains("PASS 88 exact map provider calls"));
        println!("{profile:?}: {report}");
    }
}

#[test]
fn jvm_project_generates_dependency_record_collections_without_authored_imports() {
    let fixture = Fixture::new();
    let config = "[mod]\nid='jvm-record-probe'\n[script]\ntarget='jvm'\n";
    fs::write(fixture.0.join("yog.toml"), config).unwrap();
    fs::remove_file(fixture.0.join("src/CellState.ys")).unwrap();
    let caller = r#"
using System.Collections.Generic;
public static class Ui {
    public static bool Run(string key) {
        let reply = RootMapProbe.Records((u8)2, key);
        if (reply == null || reply.IsErr()) { return false; }
        let rows: Dictionary<string, List<RootMapEntry>>? = reply.Unwrap();
        if (rows == null) { return false; }
        let forwarded = RootMapProbe.ConsumeRecords(in rows, key);
        if (forwarded == null || forwarded.IsErr()) { return false; }
        return rows[key][0].Label == key && rows[key][0].Flags[0] &&
            forwarded.Unwrap() == rows[key][0].Amount;
    }
}
"#;
    fs::write(fixture.0.join("src/Ui.ys"), caller).unwrap();
    let meta = parse_yog_toml(config).unwrap();
    let mut plan = TargetPlan::read(&fixture.0, &meta).unwrap();
    assert!(plan.rust_sources().next().is_none());
    plan.imports
        .add_dependency("root-map-probe", &root_map_probe::__yog_import_metadata())
        .unwrap();
    assert!(matches!(
        generate(&fixture.0, &meta, &plan).unwrap(),
        NativeUnit::Absent
    ));
    for (name, source) in plan.imports.editor_sources() {
        assert_eq!(fs::read_to_string(fixture.0.join(name)).unwrap(), source);
    }
    crate::script::check_project(&fixture.0, &[], &plan).unwrap();
    let generated = crate::script::jvm::generate(&fixture.0, &meta, &[], &plan).unwrap();
    let imports = generated
        .files()
        .iter()
        .find(|f| f.source_path.ends_with("RootMapProbe.g.ys"))
        .unwrap();
    assert!(imports.class.source.contains("YogExportValue.record("));
    assert!(imports.class.source.contains("\"entry-id\""));
    assert!(imports.class.source.contains("YogExportValue.map("));
    assert!(imports.class.source.contains("YogExportCalls.tryCall("));
    let Some(jdk) = std::env::var_os("YOG_TEST_JDK").or_else(|| std::env::var_os("JAVA_HOME"))
    else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "JDK required"
        );
        return;
    };
    let api =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../java-api/build/libs/yog-java-api.jar");
    if !api.is_file() {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "Java API jar required"
        );
        eprintln!("SKIPPED: no Java API jar");
        return;
    }
    let published = generated
        .files()
        .iter()
        .map(|file| artifacts::published_input(&fixture.0, Backend::Java, &file.source_path))
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let javac = PathBuf::from(jdk)
        .join("bin")
        .join(format!("javac{}", std::env::consts::EXE_SUFFIX));
    let build = yog_script_build::JvmCompile {
        javac: &javac,
        release: 17,
        classpath: std::slice::from_ref(&api),
        work: &fixture.0.join("jvm"),
    };
    yog_script_build::compile_published_jar(
        &generated,
        &published,
        &build,
        &fixture.0.join("imports.jar"),
    )
    .unwrap();
    println!("PASS actual dependency metadata -> JVM record collection import -> javac");
}

#[test]
fn native_generated_resource_constants_follow_current_resource_source() {
    use crate::yres;
    let f = Fixture::new();
    fs::create_dir_all(f.0.join("resources")).unwrap();
    let resource = f.0.join("resources/Palette.yres");
    let source = f.0.join("src/CellState.ys");
    fs::write(
        &source,
        "public sealed class Consumer { public static u32 Head() => Res.Palette.Head; }",
    )
    .unwrap();
    let meta = parse_yog_toml(CONFIG).unwrap();
    let plan = TargetPlan::read(&f.0, &meta).unwrap();
    let path =
        f.0.join(yog_ids::project::SCRIPT_GENERATED)
            .join(yog_ids::script_target::RUST)
            .join("src/CellState.g.rs");
    let write = |color: &str| {
        fs::write(
            &resource,
            format!(r##"{{"head":{{"type":"color","value":"#{color}"}}}}"##),
        )
        .unwrap()
    };
    let generate = || {
        let resources = yres::compile(&f.0, &meta.id).unwrap();
        yres::write_sources(&f.0, &resources).unwrap();
        let generated = resources
            .script_source()
            .map(|source| (yres::GENERATED_SCRIPT.to_owned(), source))
            .into_iter()
            .collect();
        generate_with_declarations(&f.0, &meta, &plan, &generated)
    };
    write("FF2E5E8C");
    generate().unwrap();
    let first = fs::read_to_string(&path).unwrap();
    write("FF6B3232");
    generate().unwrap();
    let second = fs::read_to_string(&path).unwrap();
    assert_ne!(first, second);
    assert!(!first.contains("YsRes") && !second.contains("YsRes"));
    fs::remove_file(&resource).unwrap();
    assert!(generate().is_err());
    assert!(!f.0.join(yres::GENERATED_SCRIPT).exists());
}
