//! Test real IPC over inherited pipes without requiring OS socket permissions.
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
        self.send(json!({"version":1,"op":"run","id":id,"cwd":cwd,"args":args}));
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
    let mut channel = Channel::start(env!("CARGO_BIN_EXE_yog-generator"));
    channel.ping("yog-generator");
    for id in [1, 2] {
        let (code, stdout) = channel.job(id, &dir, &["workspace", "--json"]);
        assert_eq!(code, 0);
        let output: Value = serde_json::from_slice(&stdout).unwrap();
        assert!(std::path::Path::new(output["manifestPath"].as_str().unwrap()).is_file());
        channel.ping("yog-generator");
    }
    drop(channel);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn compiler_channel_rejects_generator_commands_and_wrong_versions() {
    let mut channel = Channel::start(env!("CARGO_BIN_EXE_yog-compiler"));
    channel.ping("yog-compiler");
    channel.send(json!({"version":1,"op":"run","id":33,"cwd":std::env::current_dir().unwrap(),"args":["workspace"]}));
    assert_eq!(channel.recv()["event"], "error");
    channel.ping("yog-compiler");
    channel.send(json!({"version":9,"op":"ping"}));
    assert_eq!(channel.recv()["event"], "error");
}

#[cfg(unix)]
fn start_slow_compiler(label: &str) -> (std::path::PathBuf, Channel) {
    use std::{
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let dir = std::env::temp_dir().join(format!("yog-job-{label}-{}", std::process::id()));
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(
        dir.join("yog.toml"),
        "[mod]\nid = \"cancel-probe\"\nname = \"Cancel probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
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
    let mut command = Command::new(env!("CARGO_BIN_EXE_yog-compiler"));
    command
        .env("PATH", dir.join("bin"))
        .env_remove("YOG_PRODUCT_ID")
        .env_remove("YOG_HOME");
    let mut channel = Channel::start_command(command);
    channel.ping("yog-compiler");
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

#[cfg(unix)]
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
    channel.ping("yog-compiler");
    std::thread::sleep(Duration::from_millis(2100));
    assert!(
        !dir.join("survived").exists(),
        "a grandchild survived cancellation"
    );
    drop(channel);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn abrupt_daemon_death_cancels_active_compilation_and_releases_workspace() {
    let (dir, mut channel) = start_slow_compiler("crash");
    // Kill only the daemon, not its process group or guardian. The
    // inherited control pipe closes, making the guardian stop its job.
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
        include_str!("../../yog-script-build/tests/fixtures/native_records/CellState.ys"),
    )
    .unwrap();
    let mut generator = Channel::start(env!("CARGO_BIN_EXE_yog-generator"));
    let mut compiler = Channel::start(env!("CARGO_BIN_EXE_yog-compiler"));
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
    generator.ping("yog-generator");
    compiler.ping("yog-compiler");
    drop(generator);
    drop(compiler);
    fs::remove_dir_all(dir).unwrap();
}
