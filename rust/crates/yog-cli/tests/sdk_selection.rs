//! Exercise the real CLI and independently installed generator before mutations.
mod support;
use std::{fs, path::PathBuf, process::Command};
use yog_home::{
    Home,
    components::{Components, Installed},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "yog-cli-sdk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn run(&self, executable: &str, args: &[&str]) -> std::process::Output {
        Command::new(executable)
            .current_dir(&self.0)
            .env("YOG_HOME", self.0.join("home"))
            .env_remove("YOG_PRODUCT_ID")
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn explicit_sdk_missing_or_incompatible_fails_before_project_mutation() {
    let fixture = Fixture::new();
    fs::write(
        fixture.0.join("yog.toml"),
        "[mod]\nid = 'fixture'\n[sdk]\nversion = '1.0.0'\n",
    )
    .unwrap();
    let cli = env!("CARGO_BIN_EXE_yog");
    let generator = support::worker("yog-script-generator");
    for (exe, args) in [
        (cli, &["generate", "workspace"][..]),
        (generator, &["workspace"][..]),
    ] {
        let result = fixture.run(exe, args);
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("SDK 1.0.0 unavailable"),
            "{result:?}"
        );
        assert!(!fixture.0.join("obj").exists());
    }
    // Identity and help still work with an uninstalled project SDK.
    assert!(fixture.run(cli, &["--version"]).status.success());
    assert!(fixture.run(generator, &["--version"]).status.success());
    let missing = fixture.run(cli, &["tools", "sdk", "--json"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("SDK 1.0.0 unavailable"));
    assert!(fixture.run(cli, &["services", "stop-all"]).status.success());

    let home = Home::at(fixture.0.join("home"));
    let file = home.toolchain_sdk_file(&"1.0.0".parse().unwrap());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let components = [
        ("yog.cli", "9.0.0", cli),
        ("yog.script.generator", "9.0.0", generator),
        (
            "yog.script.compiler",
            support::worker_version("yog-script-compiler"),
            support::worker("yog-script-compiler"),
        ),
        ("yog.script.analyzer", "0.1.2", cli),
        ("rust.toolchain", env!("CARGO_PKG_RUST_VERSION"), cli),
    ];
    let mut inventory = Components::default();
    inventory.put(Installed {
        id: yog_home::components::id::TOOLCHAIN_SDK.into(),
        version: "1.0.0".into(),
        path: file.parent().unwrap().to_path_buf(),
    });
    let mut manifest = String::from("schema = 1\nversion = '1.0.0'\nprotocol = 1\n[components]\n");
    for (id, version, path) in components {
        inventory.put(Installed {
            id: id.into(),
            version: version.into(),
            path: PathBuf::from(path).canonicalize().unwrap(),
        });
        manifest.push_str(&format!("'{id}' = '{version}'\n"));
    }
    inventory.write(&home.components_file()).unwrap();
    fs::write(file, manifest).unwrap();
    let report = fixture.run(cli, &["tools", "sdk", "--json"]);
    assert!(report.status.success(), "{report:?}");
    let report: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(report["version"], "1.0.0");
    assert_eq!(report["protocol"], 1);
    assert_eq!(report["components"]["yog.cli"], "9.0.0");
    assert!(!fixture.0.join("obj").exists());
    for (exe, args, expected) in [
        (cli, &["generate", "workspace"][..], "yog.cli 9.0.0"),
        (generator, &["workspace"][..], "yog.script.generator 9.0.0"),
    ] {
        let result = fixture.run(exe, args);
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(expected),
            "{result:?}"
        );
        assert!(!fixture.0.join("obj").exists());
    }
}

#[cfg(unix)]
#[test]
fn launcher_forwards_original_arguments_and_exit_status_to_selected_cli() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    fs::write(
        fixture.0.join("yog.toml"),
        "[mod]\nid = 'fixture'\n[sdk]\nversion = '2.0.0'\n",
    )
    .unwrap();
    let delegate = fixture.0.join("selected-yog");
    // A test executable implements just the launcher boundary. Its protocol
    // and Rust ABI deliberately differ: the selected CLI, not the launcher,
    // determines whether this SDK generation is compatible.
    fs::write(&delegate, "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'yog 9.0.0'; exit 0; fi\nprintf '<%s>\\n' \"$@\"\nexit 23\n").unwrap();
    fs::set_permissions(&delegate, fs::Permissions::from_mode(0o700)).unwrap();
    let home = Home::at(fixture.0.join("home"));
    let file = home.toolchain_sdk_file(&"2.0.0".parse().unwrap());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        &file,
        "schema = 1\nversion = '2.0.0'\nprotocol = 99\n[components]\n'yog.cli' = '9.0.0'\n",
    )
    .unwrap();
    let mut inventory = Components::default();
    inventory.put(Installed {
        id: yog_home::components::id::TOOLCHAIN_SDK.into(),
        version: "2.0.0".into(),
        path: file.parent().unwrap().to_path_buf(),
    });
    inventory.put(Installed {
        id: "yog.cli".into(),
        version: "9.0.0".into(),
        path: delegate.clone(),
    });
    inventory.write(&home.components_file()).unwrap();
    let cli = env!("CARGO_BIN_EXE_yog");
    let result = fixture.run(cli, &["compile", "build", "argument with spaces"]);
    assert_eq!(result.status.code(), Some(23));
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "<compile>\n<build>\n<argument with spaces>\n"
    );
    assert!(!fixture.0.join("obj").exists());
    // A changed identity must not run the operation, even with a valid path.
    fs::write(&delegate, "#!/bin/sh\necho 'yog 9.1.0'\n").unwrap();
    let result = fixture.run(cli, &["compile", "build"]);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("does not report its receipt version")
    );
}

#[test]
fn actual_selected_cli_installation_runs_project_command() {
    let fixture = Fixture::new();
    fs::write(
        fixture.0.join("yog.toml"),
        "[mod]\nid = 'fixture'\n[sdk]\nversion = '3.0.0'\n",
    )
    .unwrap();
    let cli = env!("CARGO_BIN_EXE_yog");
    let delegate = fixture
        .0
        .join(format!("yog-selected{}", std::env::consts::EXE_SUFFIX));
    fs::copy(cli, &delegate).unwrap();
    let home = Home::at(fixture.0.join("home"));
    let file = home.toolchain_sdk_file(&"3.0.0".parse().unwrap());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut inventory = Components::default();
    inventory.put(Installed {
        id: yog_home::components::id::TOOLCHAIN_SDK.into(),
        version: "3.0.0".into(),
        path: file.parent().unwrap().to_path_buf(),
    });
    let mut manifest = String::from("schema = 1\nversion = '3.0.0'\nprotocol = 1\n[components]\n");
    for (id, version, path) in [
        ("yog.cli", env!("CARGO_PKG_VERSION"), delegate.clone()),
        (
            "yog.script.generator",
            support::worker_version("yog-script-generator"),
            PathBuf::from(support::worker("yog-script-generator")),
        ),
        (
            "yog.script.compiler",
            support::worker_version("yog-script-compiler"),
            PathBuf::from(support::worker("yog-script-compiler")),
        ),
        ("yog.script.analyzer", "0.1.2", PathBuf::from(cli)),
        (
            "rust.toolchain",
            env!("CARGO_PKG_RUST_VERSION"),
            PathBuf::from(cli),
        ),
    ] {
        inventory.put(Installed {
            id: id.into(),
            version: version.into(),
            path: path.canonicalize().unwrap(),
        });
        manifest.push_str(&format!("'{id}' = '{version}'\n"));
    }
    inventory.write(&home.components_file()).unwrap();
    fs::write(file, manifest).unwrap();
    let result = fixture.run(cli, &["tools", "schema", "yog.toml"]);
    assert!(result.status.success(), "{result:?}");
    let shape: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(shape["root"]["name"], "ManifestFile");
    assert!(!fixture.0.join("obj").exists());
    // The receipt does not fall back to the caller, even for the same version.
    fs::remove_file(delegate).unwrap();
    let result = fixture.run(cli, &["tools", "schema", "yog.toml"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid or ambiguous receipt"));
}

#[test]
fn standalone_sdk_query_is_null_and_maintenance_is_idempotent() {
    let fixture = Fixture::new();
    let cli = env!("CARGO_BIN_EXE_yog");
    let report = fixture.run(cli, &["tools", "sdk", "--json"]);
    assert!(report.status.success());
    assert_eq!(String::from_utf8_lossy(&report.stdout).trim(), "null");
    for _ in 0..2 {
        assert!(fixture.run(cli, &["services", "stop-all"]).status.success());
    }
    assert!(!fixture.0.join("home").exists());
}
