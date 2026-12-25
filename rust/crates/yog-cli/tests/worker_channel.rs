//! Test real IPC over inherited pipes without requiring OS socket permissions.
mod support;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Channel {
    child: Child,
    input: Option<ChildStdin>,
    output: ChildStdout,
}

impl Channel {
    fn start(program: &str) -> Self {
        Self::start_command(Command::new(program))
    }

    fn start_command(mut command: Command) -> Self {
        let mut child = command
            .arg("--stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        Self {
            child,
            input: Some(input),
            output,
        }
    }

    fn send(&mut self, value: Value) {
        let bytes = serde_json::to_vec(&value).unwrap();
        let input = self.input.as_mut().unwrap();
        input
            .write_all(&(bytes.len() as u32).to_be_bytes())
            .unwrap();
        input.write_all(&bytes).unwrap();
        input.flush().unwrap();
    }

    fn recv(&mut self) -> Value {
        let mut n = [0; 4];
        self.output.read_exact(&mut n).unwrap();
        let mut bytes = vec![0; u32::from_be_bytes(n) as usize];
        self.output.read_exact(&mut bytes).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn job(&mut self, id: u64, cwd: &std::path::Path, args: &[&str]) -> (i64, Vec<u8>) {
        self.job_with_environment(id, cwd, args, json!({}))
    }

    fn job_with_environment(
        &mut self,
        id: u64,
        cwd: &std::path::Path,
        args: &[&str],
        environment: Value,
    ) -> (i64, Vec<u8>) {
        self.send(
            json!({"version":1,"op":"run","id":id,"cwd":cwd,"args":args,"environment":environment}),
        );
        assert_eq!(self.recv()["event"], "started");
        let mut stdout = Vec::new();
        loop {
            let event = self.recv();
            assert_eq!(event["id"], id);
            match event["event"].as_str().unwrap() {
                "output" if event["stream"] == "stdout" => stdout.extend(
                    event["bytes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|b| b.as_u64().unwrap() as u8),
                ),
                "output" => (),
                "finished" => return (event["code"].as_i64().unwrap(), stdout),
                _ => panic!("{event}"),
            }
        }
    }

    fn ping(&mut self, role: &str) {
        self.send(json!({"version":1,"op":"ping"}));
        let event = self.recv();
        assert_eq!(event["event"], "ready");
        assert_eq!(event["service"], role);
        assert_eq!(event["build"], support::worker_version(role));
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.input.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn persistent_generator_channel_runs_two_real_jobs_and_stays_alive() {
    let dir = std::env::temp_dir().join(format!("yog-channel-{}", std::process::id()));
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("yog.toml"),
        "[mod]\nid = \"worker-probe\"\nname = \"Worker probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
    let mut channel = Channel::start(support::worker("yog-script-generator"));
    channel.ping("yog-script-generator");
    for id in [1, 2] {
        let (code, stdout) = channel.job(id, &dir, &["workspace", "--json"]);
        assert_eq!(code, 0);
        let output: Value = serde_json::from_slice(&stdout).unwrap();
        assert!(std::path::Path::new(output["manifestPath"].as_str().unwrap()).is_file());
        channel.ping("yog-script-generator");
    }
    drop(channel);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn compiler_channel_rejects_generator_commands_and_wrong_versions() {
    let mut channel = Channel::start(support::worker("yog-script-compiler"));
    channel.ping("yog-script-compiler");
    channel.send(json!({"version":1,"op":"run","id":33,"cwd":std::env::current_dir().unwrap(),"args":["workspace"]}));
    assert_eq!(channel.recv()["event"], "error");
    channel.ping("yog-script-compiler");
    channel.send(json!({"version":9,"op":"ping"}));
    assert_eq!(channel.recv()["event"], "error");
}

#[cfg(unix)]
fn create_slow_cargo(dir: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let cargo = dir.join("bin/cargo");
    fs::write(
        &cargo,
        format!(
            "#!/bin/sh\n(/bin/sleep 2; /usr/bin/touch '{}') &\n/usr/bin/touch '{}'\nwait\n",
            dir.join("survived").display(),
            dir.join("started").display()
        ),
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(windows)]
fn create_slow_cargo(dir: &std::path::Path) {
    // A native, isolated fixture. It spawns one actual descendant, which
    // writes a marker only if the daemon's Job Object failed to kill it.
    let source = dir.join("fake-cargo.rs");
    fs::write(
        &source,
        r#"
use std::{fs, path::PathBuf, process::Command, thread, time::Duration};
fn main() {
    let root = PathBuf::from(std::env::var_os("YOG_TEST_MARKER_ROOT").unwrap());
    if std::env::args().nth(1).as_deref() == Some("--child") {
        thread::sleep(Duration::from_secs(2));
        fs::write(root.join("survived"), "").unwrap();
    } else {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--child").spawn().unwrap();
        fs::write(root.join("started"), "").unwrap();
        child.wait().unwrap();
    }
}
"#,
    )
    .unwrap();
    let output = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--crate-name")
        .arg("fake_cargo")
        .arg(&source)
        .arg("-o")
        .arg(dir.join("bin/cargo.exe"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn start_slow_compiler(label: &str) -> (std::path::PathBuf, Channel) {
    use std::time::{Duration, Instant};
    let dir = std::env::temp_dir().join(format!("yog-job-{label}-{}", std::process::id()));
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(
        dir.join("yog.toml"),
        "[mod]\nid = \"cancel-probe\"\nname = \"Cancel probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
    create_slow_cargo(&dir);
    let mut command = Command::new(support::worker("yog-script-compiler"));
    command
        .env("PATH", dir.join("bin"))
        .env("YOG_TEST_MARKER_ROOT", &dir)
        .env_remove("YOG_PRODUCT_ID")
        .env_remove("YOG_HOME");
    let mut channel = Channel::start_command(command);
    channel.ping("yog-script-compiler");
    channel.send(json!({"version":1,"op":"run","id":9,"cwd":dir,"args":["check"]}));
    assert_eq!(channel.recv()["event"], "started");
    let start = Instant::now();
    while !dir.join("started").exists() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "compiler job never started cargo"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    (dir, channel)
}

#[test]
fn cancel_over_channel_stops_real_compiler_job_tree_and_keeps_daemon_alive() {
    use std::time::Duration;
    let (dir, mut channel) = start_slow_compiler("cancel");
    channel.send(json!({"version":1,"op":"cancel","id":99}));
    channel.send(json!({"version":1,"op":"cancel","id":9}));
    let mut wrong_id = false;
    loop {
        let event = channel.recv();
        match event["event"].as_str().unwrap() {
            "output" => (),
            "error" => wrong_id = true,
            "finished" => {
                assert_eq!(event["id"], 9);
                assert_eq!(event["code"], 130);
                break;
            }
            _ => panic!("{event}"),
        }
    }
    assert!(wrong_id);
    channel.ping("yog-script-compiler");
    std::thread::sleep(Duration::from_millis(2100));
    assert!(
        !dir.join("survived").exists(),
        "a grandchild survived cancellation"
    );
    drop(channel);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn abrupt_daemon_death_cancels_active_compilation_and_releases_workspace() {
    let (dir, mut channel) = start_slow_compiler("crash");
    // Kill only the daemon. Unix closes the guardian control pipe, while
    // Windows closes the owned Job Object; both terminate the tree.
    channel.child.kill().unwrap();
    channel.child.wait().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2100));
    assert!(
        !dir.join("survived").exists(),
        "a grandchild survived daemon death"
    );
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join("obj/worker.lock"))
        .unwrap();
    assert!(
        file.try_lock().is_ok(),
        "workspace lock survived daemon death"
    );
    drop(file);
    drop(channel);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn persistent_native_workers_accept_independent_generation_and_compilation_jobs() {
    let dir = std::env::temp_dir().join(format!("yog-native-channel-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("CellState.ys"),
        include_str!("fixtures/CellState.ys"),
    )
    .unwrap();
    let mut generator = Channel::start(support::worker("yog-script-generator"));
    let mut compiler = Channel::start(support::worker("yog-script-compiler"));
    let (code, first) = generator.job(1, &dir, &["script", "CellState.ys"]);
    assert_eq!(code, 0);
    let (code, second) = generator.job(2, &dir, &["script", "CellState.ys"]);
    assert_eq!(code, 0);
    assert_eq!(first, second);
    fs::write(dir.join("CellState.g.rs"), first).unwrap();
    fs::remove_file(dir.join("CellState.ys")).unwrap();
    let args = [
        "native",
        "CellState.g.rs",
        "--out",
        "libcell.rlib",
        "--crate-name",
        "cell",
    ];
    assert_eq!(compiler.job(1, &dir, &args).0, 0);
    let artifact = fs::read(dir.join("libcell.rlib")).unwrap();
    fs::write(dir.join("CellState.g.rs"), "invalid Rust").unwrap();
    assert_ne!(compiler.job(2, &dir, &args).0, 0);
    assert_eq!(fs::read(dir.join("libcell.rlib")).unwrap(), artifact);
    generator.ping("yog-script-generator");
    compiler.ping("yog-script-compiler");
    drop(generator);
    drop(compiler);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repeated_jobs_use_their_own_build_environment_not_daemon_startup() {
    let dir = std::env::temp_dir().join(format!("yog-job-env-{}", std::process::id()));
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("yog.toml"),
        "[mod]\nid = \"env-probe\"\nname = \"Environment probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
    let mut daemon = Command::new(support::worker("yog-script-generator"));
    daemon
        .env("YOG_API_VERSION", "0.1.0")
        .env_remove("YOG_PRODUCT_ID");
    let mut channel = Channel::start_command(daemon);
    for (id, version) in [(1, "0.71.0"), (2, "0.72.0")] {
        let (code, _) = channel.job_with_environment(
            id,
            &dir,
            &["workspace", "--json"],
            json!({"api_version":version}),
        );
        assert_eq!(code, 0);
        let manifest = fs::read_to_string(dir.join("obj/Cargo.toml")).unwrap();
        assert!(
            manifest.contains(&format!("yog-api = \"{version}\"")),
            "{manifest}"
        );
    }
    assert_eq!(channel.job(3, &dir, &["workspace", "--json"]).0, 0);
    let manifest = fs::read_to_string(dir.join("obj/Cargo.toml")).unwrap();
    for stale in ["0.1.0", "0.71.0", "0.72.0"] {
        assert!(
            !manifest.contains(&format!("yog-api = \"{stale}\"")),
            "{manifest}"
        );
    }
    let first_diagnostics = dir.join("first.diagnostics");
    let second_diagnostics = dir.join("second.diagnostics");
    for (id, path) in [(4, &first_diagnostics), (5, &second_diagnostics)] {
        let (code, _) = channel.job_with_environment(
            id,
            &dir,
            &["script", "missing.ys"],
            json!({"diagnostics":path}),
        );
        assert_ne!(code, 0);
        assert!(fs::metadata(path).unwrap().len() > 0);
    }
    let previous = fs::read(&second_diagnostics).unwrap();
    assert_ne!(channel.job(6, &dir, &["script", "missing.ys"]).0, 0);
    assert_eq!(fs::read(&second_diagnostics).unwrap(), previous);
    channel.ping("yog-script-generator");
    drop(channel);
    fs::remove_dir_all(dir).unwrap();
}
