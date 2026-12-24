//! Exercise the real default route from simultaneous CLI invocations.
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Profile {
    root: PathBuf,
    cli: PathBuf,
}

impl Profile {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("yog-managed-cli-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let copy = |name: &str, source: &str| {
            let path = root.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            fs::copy(source, &path).unwrap();
            path
        };
        let cli = copy("yog", env!("CARGO_BIN_EXE_yog"));
        copy("yog-generator", env!("CARGO_BIN_EXE_yog-generator"));
        copy("yog-compiler", env!("CARGO_BIN_EXE_yog-compiler"));
        // Intentionally no analyzer, no installed receipt and no PATH fallback.
        Self { root, cli }
    }

    fn command(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(&self.cli);
        command
            .current_dir(cwd)
            .env("YOG_HOME", self.root.join("home"))
            .env_remove("YOG_PRODUCT_ID")
            .args(args);
        command
    }

    fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        self.command(cwd, args).output().unwrap()
    }

    fn status(&self) -> Value {
        let output = self.run(&self.root, &["services", "status", "--json"]);
        serde_json::from_slice(&ok(output)).unwrap()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = self.run(&self.root, &["services", "stop"]);
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn ok(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn service<'a>(status: &'a Value, name: &str) -> &'a Value {
    status["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["service"] == name)
        .unwrap()
}

#[test]
fn default_route_starts_once_and_does_not_require_analyzer() {
    let profile = Profile::new();
    let source = profile.root.join("CellState.ys");
    fs::write(&source, include_str!("fixtures/CellState.ys")).unwrap();
    // Two distinct jobs, concurrently starting a fresh profile.
    fs::write(
        profile.root.join("standalone.g.rs"),
        "pub fn value() -> i32 { 42 }",
    )
    .unwrap();
    let compile = [
        "compile",
        "native",
        "standalone.g.rs",
        "--out",
        "libstandalone.rlib",
        "--crate-name",
        "standalone",
    ];
    let generate = ["generate", "script", "CellState.ys"];
    let generated = std::thread::scope(|scope| {
        let first = scope.spawn(|| profile.run(&profile.root, &generate));
        let second = scope.spawn(|| profile.run(&profile.root, &compile));
        let generated = ok(first.join().unwrap());
        ok(second.join().unwrap());
        generated
    });
    assert!(profile.root.join("libstandalone.rlib").is_file());
    assert!(String::from_utf8_lossy(&generated).contains("pub struct YsCellState"));
    let first = profile.status();
    assert_eq!(service(&first, "yog-generator")["event"], "ready");
    assert_eq!(service(&first, "yog-compiler")["event"], "ready");
    // All-service startup and Installer health must reject incomplete installation.
    let all = profile.run(&profile.root, &["services", "start"]);
    assert!(!all.status.success());
    assert!(String::from_utf8_lossy(&all.stderr).contains("yog-script-analyzer"));
    assert!(
        !profile
            .run(&profile.root, &["services", "status", "--require-ready"])
            .status
            .success()
    );
    let failure = profile.run(&profile.root, &["generate", "workspace", "--invalid"]);
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("usage: yog prepare"));
    assert_eq!(ok(profile.run(&profile.root, &generate)), generated);
    let workspace = profile.root.join("workspace");
    fs::create_dir_all(workspace.join("src")).unwrap();
    fs::write(
        workspace.join("yog.toml"),
        "[mod]\nid = \"profile-env\"\nname = \"Profile environment\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(workspace.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
    for version in ["0.71.0", "0.72.0"] {
        let output = profile
            .command(&workspace, &["generate", "workspace", "--json"])
            .env("YOG_API_VERSION", version)
            .output()
            .unwrap();
        ok(output);
        let manifest = fs::read_to_string(workspace.join("obj/Cargo.toml")).unwrap();
        assert!(
            manifest.contains(&format!("yog-api = \"{version}\"")),
            "{manifest}"
        );
    }
    let second = profile.status();
    for role in ["yog-generator", "yog-compiler"] {
        assert_eq!(service(&first, role)["pid"], service(&second, role)["pid"]);
        assert_eq!(service(&second, role)["generation"], 1);
    }
    assert_eq!(
        service(&second, "yog-script-analyzer")["event"],
        "unavailable"
    );
    // A real maintenance lease prevents new jobs from starting.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(
            profile
                .root
                .join("home/maintenance/standalone/service.lock"),
        )
        .unwrap();
    lock.try_lock().unwrap();
    let blocked = profile.run(&profile.root, &generate);
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("maintenance"));
    drop(lock);
    assert_eq!(ok(profile.run(&profile.root, &generate)), generated);
    ok(profile.run(&profile.root, &["services", "stop"]));
}
