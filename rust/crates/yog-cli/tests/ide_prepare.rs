//! The editor's project graph needs neither a healthy build nor Cargo.

mod support;
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    time::SystemTime,
};

const MANIFEST: &str = r#"
[mod]
id = "ide-probe"
name = "IDE probe"
version = "0.1.0"
description = "Prepare without checking"
"#;
const LOCK: &str = "version = 4\n\n[[package]]\nname = \"yog-api\"\nversion = \"0.109.0\"\n";

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("yog-ide-{name}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("yog.toml"), MANIFEST).unwrap();
        Self(root)
    }

    fn command(&self, args: &[&str]) -> Output {
        self.run(env!("CARGO_BIN_EXE_yog"), args)
    }

    fn run(&self, executable: &str, args: &[&str]) -> Output {
        let mut command = Command::new(executable);
        command.current_dir(&self.0).args(args);
        // No real Cargo/rustup can run in these fixtures. On Unix a fake Cargo
        // records any attempted invocation, including a version lookup.
        let bin = self.0.join("fake-bin");
        std::fs::create_dir_all(&bin).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let cargo = bin.join("cargo");
            std::fs::write(
                &cargo,
                "#!/bin/sh\necho called > cargo-was-called\nexit 99\n",
            )
            .unwrap();
            std::fs::set_permissions(cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let output = command
            .env("PATH", &bin)
            .env_remove(yog_ids::env::API_PATH)
            .env_remove(yog_ids::env::API_VERSION)
            .output()
            .unwrap();
        assert!(!self.0.join("cargo-was-called").exists());
        assert!(
            !self
                .0
                .join(yog_ids::project::OBJ)
                .join("cargo-was-called")
                .exists()
        );
        output
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn assert_ok(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn product_profile_cannot_prepare_or_build_with_an_unselected_abi_compiler() {
    let project = Project::new("wrong-profile");
    let home = project.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(yog_home::profile::FILE),
        "[selections.stable.versions]\n'rust.toolchain' = ['1.99.0']\n",
    )
    .unwrap();
    for args in [&["prepare", "--json"][..], &["build"][..]] {
        let output = Command::new(env!("CARGO_BIN_EXE_yog"))
            .current_dir(&project.0)
            .args(args)
            .env(yog_ids::env::HOME, &home)
            .env(yog_home::profile::PRODUCT_ENV, "stable")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("rust.toolchain 1.100.0 is not selected")
        );
        assert!(!project.0.join(yog_ids::project::OBJ).exists());
    }
}

#[test]
fn ide_graph_survives_broken_sources_and_preserves_existing_files() {
    let project = Project::new("broken");
    let root = &project.0;
    std::fs::create_dir_all(root.join(".vscode")).unwrap();
    let settings = root.join(".vscode/settings.json");
    std::fs::write(&settings, "{\"editor.tabSize\": 4}\n").unwrap();
    std::fs::write(root.join("yog.lock"), LOCK).unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn value() -> u32 { 42 }").unwrap();
    std::fs::write(root.join("src/Bad.ys"), "i32 Bad() => Missing;").unwrap();
    std::fs::write(root.join("src/a_bad.yui"), "<Screen").unwrap();
    std::fs::write(
        root.join("src/z_good.yui"),
        "<Screen id=\"ide-probe:main\"/>",
    )
    .unwrap();

    let output = project.command(&["prepare", "--json"]);
    assert_ok(&output);
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let manifest = root.join(yog_ids::project::OBJ).join("Cargo.toml");
    assert_eq!(
        Path::new(response["manifestPath"].as_str().unwrap()),
        manifest
    );
    let graph = std::fs::read_to_string(&manifest).unwrap();
    assert!(graph.contains("path       = \"../src/lib.rs\""), "{graph}");
    assert!(graph.contains("yog-api = \"=0.109.0\""), "{graph}");
    let lock = manifest.with_file_name("Cargo.lock");
    assert_eq!(std::fs::read_to_string(&lock).unwrap(), LOCK);
    assert_eq!(
        std::fs::read_to_string(root.join("yog.lock")).unwrap(),
        LOCK
    );
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        "{\"editor.tabSize\": 4}\n"
    );
    assert!(
        root.join(yog_ids::project::GENERATED)
            .join("z_good.g.rs")
            .is_file()
    );

    // A repeat is a no-op on identical graph files; do not overwrite a lock
    // Cargo already generated in the build directory.
    std::fs::write(&lock, "existing generated lock").unwrap();
    let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(12345);
    std::fs::File::open(&manifest)
        .unwrap()
        .set_modified(time)
        .unwrap();
    assert_ok(&project.command(&["prepare"]));
    assert_eq!(
        std::fs::metadata(&manifest).unwrap().modified().unwrap(),
        time
    );
    assert_eq!(
        std::fs::read_to_string(&lock).unwrap(),
        "existing generated lock"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("yog.lock")).unwrap(),
        LOCK
    );
    assert!(
        !project.command(&["check"]).status.success(),
        "build/check is still strict"
    );
}

#[test]
fn script_only_project_has_an_offline_graph_without_a_lock_or_editor_files() {
    let project = Project::new("script");
    let root = &project.0;
    std::fs::write(root.join("src/Broken.ys"), "i32 Broken() => Missing;").unwrap();
    let output = project.command(&["prepare"]);
    assert_ok(&output);
    let manifest = root.join(yog_ids::project::OBJ).join("Cargo.toml");
    assert_eq!(
        std::str::from_utf8(&output.stdout).unwrap().trim(),
        manifest.to_str().unwrap()
    );
    assert!(
        std::fs::read_to_string(&manifest)
            .unwrap()
            .contains("generated/mod.g.rs")
    );
    assert!(
        root.join(yog_ids::project::GENERATED)
            .join("mod.g.rs")
            .is_file()
    );
    assert!(!manifest.with_file_name("Cargo.lock").exists());
    assert!(!root.join("yog.lock").exists());
    assert!(!root.join(".vscode").exists());
}

#[test]
fn script_screen_generates_both_languages_through_the_cli() {
    let project = Project::new("script-screen");
    let screen = project.0.join("src/Workbench.yui");
    std::fs::write(&screen, r#"<Screen id="ide-probe:workbench" x:Language="YogScript" x:ViewModel="WorkbenchViewModel"><TextBox text="{x:Bind Text, Mode=TwoWay}"/></Screen>"#).unwrap();
    std::fs::write(
        project.0.join("src/WorkbenchViewModel.ys"),
        "public class WorkbenchViewModel { public string Text = \"Hello\"; }",
    )
    .unwrap();
    assert_ok(&project.command(&["ui", "gen"]));
    assert_ok(&project.command(&["prepare"]));
    let generated = project.0.join(yog_ids::project::GENERATED);
    let native = std::fs::read_to_string(generated.join("Workbench.g.rs")).unwrap();
    let script =
        std::fs::read_to_string(generated.join("GeneratedYui576f726b62656e6368.yui.g.ys")).unwrap();
    let root = std::fs::read_to_string(generated.join("mod.g.rs")).unwrap();
    assert!(native.contains("::yog_api::call_export"));
    assert!(script.contains("vm.Text = text;"));
    assert!(root.contains("Workbench.g.rs"));
    assert!(root.contains("::register(registry)"));
}

#[test]
fn direct_workspace_generation_runs_real_worker() {
    let project = Project::new("grouped-worker");
    std::fs::write(project.0.join("src/lib.rs"), "pub fn value() -> u32 { 42 }").unwrap();
    let output = project.run(
        support::worker("yog-script-generator"),
        &["workspace", "--json"],
    );
    assert_ok(&output);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(Path::new(json["manifestPath"].as_str().unwrap()).is_file());
}

#[test]
fn ide_native_partition_uses_fresh_content_constants() {
    let project = Project::new("native-content");
    let root = &project.0;
    std::fs::write(
        root.join("yog.toml"),
        format!("{MANIFEST}\n[script]\ntarget='rust'\n"),
    )
    .unwrap();
    std::fs::create_dir_all(root.join("content")).unwrap();
    let block = root.join("content/lamp.yblock");
    std::fs::write(
        &block,
        r#"{ "name": "Lamp", "model": { "parent": "cube_all", "textures": { "all": "@texture:minecraft:block/stone" } } }"#,
    )
    .unwrap();
    std::fs::write(
        root.join("src/Consumer.ys"),
        "mod Consumer { public static bool Matches(string id) => id == Blocks.Lamp; }",
    )
    .unwrap();
    assert!(!root.join(yog_ids::project::OBJ).exists());
    let output = project.command(&["prepare"]);
    assert_ok(&output);
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(
        !diagnostics.contains("IDE native script binding"),
        "{diagnostics}"
    );
    let manifest = root.join(yog_ids::project::OBJ).join("Cargo.toml");
    let graph = std::fs::read_to_string(&manifest).unwrap();
    assert!(graph.contains("yog-script-native"), "{graph}");
    let generated = root
        .join(yog_ids::project::SCRIPT_GENERATED)
        .join(yog_ids::script_target::RUST)
        .join("src/Consumer.g.rs");
    assert!(
        std::fs::read_to_string(generated)
            .unwrap()
            .contains("ide-probe:lamp")
    );
    std::fs::remove_file(block).unwrap();
    let output = project.command(&["prepare"]);
    assert_ok(&output);
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostics.contains("IDE native script binding"),
        "{diagnostics}"
    );
    assert!(
        !std::fs::read_to_string(manifest)
            .unwrap()
            .contains("yog-script-native")
    );
}
