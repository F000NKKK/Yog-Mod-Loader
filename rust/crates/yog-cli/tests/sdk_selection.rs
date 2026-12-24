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

    let home = Home::at(fixture.0.join("home"));
    let file = home.toolchain_sdk_file(&"1.0.0".parse().unwrap());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let components = [
        ("yog.cli", "9.0.0", cli),
        ("yog.script.generator", "9.0.0", generator),
        (
            "yog.script.compiler",
            "0.1.0",
            support::worker("yog-script-compiler"),
        ),
        ("yog.script.analyzer", "0.1.2", cli),
        ("rust.toolchain", env!("CARGO_PKG_RUST_VERSION"), cli),
    ];
    let mut inventory = Components::default();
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
