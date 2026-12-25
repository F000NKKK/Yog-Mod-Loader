//! Exercise the real default route from simultaneous CLI invocations.
mod support;
use serde_json::Value;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Profile {
    root: PathBuf,
    cli: PathBuf,
}

impl Profile {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "yog-managed-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let copy = |name: &str, source: &str| {
            let path = root.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            fs::copy(source, &path).unwrap();
            path
        };
        let cli = copy("yog", env!("CARGO_BIN_EXE_yog"));
        copy(
            "yog-script-generator",
            support::worker("yog-script-generator"),
        );
        copy(
            "yog-script-compiler",
            support::worker("yog-script-compiler"),
        );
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

    fn execute(&self, mut command: Command) -> Result<Output, String> {
        let label = format!("{command:?}");
        eprintln!("managed CLI start: {label}");
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| error.to_string())?;
        let stdout = read_pipe(child.stdout.take().unwrap());
        let stderr = read_pipe(child.stderr.take().unwrap());
        let deadline = Instant::now() + Duration::from_secs(40);
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(self.diagnostic(&label, "process did not exit"));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        eprintln!("managed CLI process exited: {label}: {status}");
        // Independent, synchronous watchdog; do not wait indefinitely for
        // a runtime shutdown or a pipe inherited by the detached supervisor.
        let stdout = stdout
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| self.diagnostic(&label, "stdout pipe did not close"))?
            .map_err(|error| error.to_string())?;
        let stderr = stderr
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| self.diagnostic(&label, "stderr pipe did not close"))?
            .map_err(|error| error.to_string())?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }

    fn diagnostic(&self, label: &str, detail: &str) -> String {
        let profiles = self.root.join("home/workers/standalone");
        let mut logs = Vec::new();
        if let Ok(entries) = fs::read_dir(profiles) {
            for entry in entries.flatten() {
                let log = entry.path().join("supervisor.log");
                if let Ok(contents) = fs::read_to_string(&log) {
                    logs.push(format!("{}:\n{contents}", log.display()));
                }
            }
        }
        format!("{label}: {detail}; supervisor logs:\n{}", logs.join("\n"))
    }

    fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        let output = self.execute(self.command(cwd, args)).unwrap();
        if !output.status.success() {
            eprintln!(
                "{}",
                self.diagnostic("managed CLI", &String::from_utf8_lossy(&output.stderr))
            );
        }
        output
    }

    fn status(&self) -> Value {
        let output = self.run(&self.root, &["services", "status", "--json"]);
        serde_json::from_slice(&ok(output)).unwrap()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        if let Err(error) = self.execute(self.command(&self.root, &["services", "stop-all"])) {
            eprintln!("managed CLI cleanup: {error}");
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn read_pipe(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<std::io::Result<Vec<u8>>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = send.send(pipe.read_to_end(&mut bytes).map(|_| bytes));
    });
    receive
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
    assert_eq!(service(&first, "yog-script-generator")["event"], "ready");
    assert_eq!(service(&first, "yog-script-compiler")["event"], "ready");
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
        let mut command = profile.command(&workspace, &["generate", "workspace", "--json"]);
        command.env("YOG_API_VERSION", version);
        let output = profile.execute(command).unwrap();
        ok(output);
        let manifest = fs::read_to_string(workspace.join("obj/Cargo.toml")).unwrap();
        assert!(
            manifest.contains(&format!("yog-api = \"{version}\"")),
            "{manifest}"
        );
    }
    let second = profile.status();
    for role in ["yog-script-generator", "yog-script-compiler"] {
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

#[test]
fn cold_start_returns_caller_output_while_supervisor_stays_alive() {
    let profile = Profile::new();
    fs::write(
        profile.root.join("CellState.ys"),
        include_str!("fixtures/CellState.ys"),
    )
    .unwrap();
    let generated = ok(profile.run(&profile.root, &["generate", "script", "CellState.ys"]));
    assert!(String::from_utf8_lossy(&generated).contains("pub struct YsCellState"));
    let status = profile.status();
    assert_eq!(service(&status, "yog-script-generator")["event"], "ready");
    ok(profile.run(&profile.root, &["services", "stop"]));
}

#[test]
fn stop_all_reaps_two_sdk_supervisors_using_shared_worker_receipts() {
    use yog_home::{
        Home,
        components::{Components, Installed, id},
    };
    let profile = Profile::new();
    let home = Home::at(profile.root.join("home"));
    let mut inventory = Components::default();
    let executable = |name| {
        profile
            .root
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    fs::copy(
        support::worker("yog-script-analyzer"),
        executable("yog-script-analyzer"),
    )
    .unwrap();
    // Match the Installer's receipt: the Rustup proxy directory, not the
    // resolved rustc executable inside a toolchain's sysroot.
    let rust_bin = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .find(|dir| {
            ["rustup", "rustc", "cargo"].iter().all(|tool| {
                dir.join(format!("{tool}{}", std::env::consts::EXE_SUFFIX))
                    .is_file()
            })
        })
        .expect("Rustup proxy directory");
    let mut components = String::new();
    for (component, version, path) in [
        ("yog.cli", env!("CARGO_PKG_VERSION"), profile.cli.clone()),
        (
            "yog.script.generator",
            support::worker_version("yog-script-generator"),
            executable("yog-script-generator"),
        ),
        (
            "yog.script.compiler",
            support::worker_version("yog-script-compiler"),
            executable("yog-script-compiler"),
        ),
        (
            "yog.script.analyzer",
            support::worker_version("yog-script-analyzer"),
            executable("yog-script-analyzer"),
        ),
        (id::RUST_TOOLCHAIN, env!("CARGO_PKG_RUST_VERSION"), rust_bin),
    ] {
        inventory.put(Installed {
            id: component.into(),
            version: version.into(),
            path: path.canonicalize().unwrap(),
        });
        components.push_str(&format!("'{component}' = '{version}'\n"));
    }
    let mut projects = Vec::new();
    for version in ["1.0.0", "2.0.0"] {
        let file = home.toolchain_sdk_file(&version.parse().unwrap());
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &file,
            format!("schema = 1\nversion = '{version}'\nprotocol = 1\n[components]\n{components}"),
        )
        .unwrap();
        inventory.put(Installed {
            id: id::TOOLCHAIN_SDK.into(),
            version: version.into(),
            path: file.parent().unwrap().into(),
        });
        let project = profile.root.join(format!("project-{version}"));
        fs::create_dir(&project).unwrap();
        fs::write(
            project.join("yog.toml"),
            format!("[mod]\nid='fixture'\n[sdk]\nversion='{version}'\n"),
        )
        .unwrap();
        fs::write(
            project.join("CellState.ys"),
            include_str!("fixtures/CellState.ys"),
        )
        .unwrap();
        projects.push(project);
    }
    inventory.write(&home.components_file()).unwrap();
    for project in &projects {
        let generated = ok(profile.run(project, &["generate", "script", "CellState.ys"]));
        assert!(String::from_utf8_lossy(&generated).contains("pub struct YsCellState"));
        let status: Value =
            serde_json::from_slice(&ok(profile.run(project, &["services", "status", "--json"])))
                .unwrap();
        assert_eq!(service(&status, "yog-script-generator")["event"], "ready");
    }
    // A project-neutral lifecycle command stops both exact SDK profiles
    // without requiring their project manifests or deleting installations.
    ok(profile.run(&profile.root, &["services", "stop-all"]));
    for project in &projects {
        let status: Value =
            serde_json::from_slice(&ok(profile.run(project, &["services", "status", "--json"])))
                .unwrap();
        assert_eq!(status["services"], serde_json::json!([]));
    }
    assert!(executable("yog-script-generator").is_file());
    assert!(executable("yog-script-analyzer").is_file());
}
