//! Exercise exact SDK dispatch using real executables from an external,
//! product-bound Cargo bin directory in a terminal without a product identity.
mod support;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use yog_home::{
    Home,
    components::{Components, Installed, id},
};

struct Fixture {
    root: PathBuf,
    bin: PathBuf,
    home: Home,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "yog-external-sdk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bin = root.join(".cargo").join("bin");
        fs::create_dir_all(&bin).unwrap();
        let home = Home::at(root.join("home"));
        fs::write(
            root.join("yog.toml"),
            "[mod]\nid='fixture'\n[sdk]\nversion='1.0.0'\n",
        )
        .unwrap();
        Self { root, bin, home }
    }

    fn copy(&self, name: &str, source: &str) -> PathBuf {
        let path = self
            .bin
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        fs::copy(source, &path).unwrap();
        path
    }

    fn run(&self, product: Option<&str>, args: &[&str]) -> Output {
        self.run_executable(Path::new(env!("CARGO_BIN_EXE_yog")), product, args)
    }

    fn run_executable(&self, executable: &Path, product: Option<&str>, args: &[&str]) -> Output {
        let mut command = Command::new(executable);
        command
            .current_dir(&self.root)
            .env("YOG_HOME", self.home.root())
            .env("PATH", &self.bin)
            .env_remove("YOG_PRODUCT_ID")
            .args(args);
        if let Some(product) = product {
            command.env("YOG_PRODUCT_ID", product);
        }
        let result = command.output().unwrap();
        if !result.status.success() {
            eprintln!(
                "{executable:?} {args:?}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        result
    }

    fn manifest(&self, external: &[Installed]) -> PathBuf {
        let path = self.home.toolchain_sdk_file(&"1.0.0".parse().unwrap());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut manifest = String::from("schema=1\nversion='1.0.0'\nprotocol=1\n[components]\n");
        for item in external {
            manifest.push_str(&format!("'{}'='{}'\n", item.id, item.version));
        }
        fs::write(&path, manifest).unwrap();
        path
    }

    fn profiles(&self, profiles: &[(&str, &[Installed])]) {
        let mut receipt = String::new();
        for (product, entries) in profiles {
            receipt.push_str(&format!("[selections.{product}.versions]\n"));
            for item in *entries {
                receipt.push_str(&format!("'{}'=['{}']\n", item.id, item.version));
            }
            for item in *entries {
                receipt.push_str(&format!(
                    "[[external.{product}]]\nid='{}'\nversion='{}'\npath={:?}\n",
                    item.id,
                    item.version,
                    item.path.to_string_lossy()
                ));
            }
        }
        fs::write(self.home.root().join(yog_home::profile::FILE), receipt).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.run(None, &["services", "stop-all"]);
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn installed(component: &str, version: &str, path: PathBuf) -> Installed {
    Installed {
        id: component.into(),
        version: version.into(),
        path,
    }
}

fn output(result: Output) -> Vec<u8> {
    assert!(result.status.success(), "{result:?}");
    result.stdout
}

fn rust_proxies() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .find(|dir| {
            ["rustup", "rustc", "cargo"].iter().all(|tool| {
                dir.join(format!("{tool}{}", std::env::consts::EXE_SUFFIX))
                    .is_file()
            })
        })
        .expect("Rustup proxy directory")
}

#[test]
fn explicit_sdk_dispatches_manual_cli_and_workers_without_product_environment() {
    let fixture = Fixture::new();
    let mut external = vec![installed(
        "yog.cli",
        env!("CARGO_PKG_VERSION"),
        fixture.copy("yog", env!("CARGO_BIN_EXE_yog")),
    )];
    for (component, worker) in [
        ("yog.script.generator", "yog-script-generator"),
        ("yog.script.compiler", "yog-script-compiler"),
        ("yog.script.analyzer", "yog-script-analyzer"),
    ] {
        external.push(installed(
            component,
            support::worker_version(worker),
            fixture.copy(worker, support::worker(worker)),
        ));
    }
    external.push(installed(
        id::RUST_TOOLCHAIN,
        env!("CARGO_PKG_RUST_VERSION"),
        rust_proxies(),
    ));
    let manifest = fixture.manifest(&external);
    let mut inventory = Components::default();
    inventory.put(installed(
        id::TOOLCHAIN_SDK,
        "1.0.0",
        manifest.parent().unwrap().into(),
    ));
    inventory.write(&fixture.home.components_file()).unwrap();
    fixture.profiles(&[("stable", &external), ("nightly", &external)]);
    let inventory_before = fs::read(fixture.home.components_file()).unwrap();
    let receipt_path = fixture.home.root().join(yog_home::profile::FILE);
    let receipt_before = fs::read(&receipt_path).unwrap();

    let sdk: serde_json::Value =
        serde_json::from_slice(&output(fixture.run(None, &["tools", "sdk", "--json"]))).unwrap();
    assert_eq!(sdk["components"]["yog.cli"], env!("CARGO_PKG_VERSION"));
    let schema: serde_json::Value =
        serde_json::from_slice(&output(fixture.run(None, &["tools", "schema", "yog.toml"])))
            .unwrap();
    assert_eq!(schema["root"]["name"], "ManifestFile");
    assert!(!fixture.root.join("obj").exists());

    fs::write(
        fixture.root.join("CellState.ys"),
        include_str!("fixtures/CellState.ys"),
    )
    .unwrap();
    let generated =
        output(fixture.run_executable(&external[1].path, None, &["script", "CellState.ys"]));
    assert!(String::from_utf8_lossy(&generated).contains("pub struct YsCellState"));
    output(fixture.run(None, &["services", "stop-all"]));
    assert_eq!(
        fs::read(fixture.home.components_file()).unwrap(),
        inventory_before
    );
    assert_eq!(fs::read(&receipt_path).unwrap(), receipt_before);
    assert!(external.iter().all(|item| item.path.exists()));

    // Conflicting product bindings cannot select an arbitrary terminal CLI.
    let mut different = external.clone();
    different[0].path = fixture.copy("other-yog", env!("CARGO_BIN_EXE_yog"));
    fixture.profiles(&[("stable", &external), ("nightly", &different)]);
    let conflict = fixture.run(None, &["tools", "schema", "yog.toml"]);
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("ambiguous external bindings"));
    // An explicitly inherited product is still resolved only against its own profile.
    output(fixture.run(Some("stable"), &["tools", "schema", "yog.toml"]));
    let unselected = fixture.run(Some("unselected"), &["tools", "schema", "yog.toml"]);
    assert!(!unselected.status.success());
    assert!(String::from_utf8_lossy(&unselected.stderr).contains("missing rust.toolchain"));

    // The launcher probes real executable identity before running the operation.
    let mut wrong = external.clone();
    wrong[0].version = "9.0.0".into();
    fixture.manifest(&wrong);
    fixture.profiles(&[("stable", &wrong)]);
    let mismatch = fixture.run(None, &["tools", "schema", "yog.toml"]);
    assert!(!mismatch.status.success());
    assert!(
        String::from_utf8_lossy(&mismatch.stderr).contains("does not report its receipt version")
    );
    assert_eq!(
        fs::read(fixture.home.components_file()).unwrap(),
        inventory_before
    );
    assert!(external.iter().all(|item| item.path.exists()));
}
