#![cfg(unix)]
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::PathBuf,
    process::{Child, Command},
    time::{Duration, Instant},
};

struct Service {
    child: Child,
    dir: PathBuf,
    socket: PathBuf,
}

impl Service {
    fn start(name: &str, program: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("yog-ipc-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let socket = dir.join("worker.sock");
        let child = Command::new(program)
            .arg("--listen")
            .arg(&socket)
            .spawn()
            .unwrap();
        let service = Self { child, dir, socket };
        let start = Instant::now();
        while UnixStream::connect(&service.socket).is_err() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "service did not start"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        service
    }

    fn connect(&self) -> UnixStream {
        let stream = UnixStream::connect(&self.socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn send(stream: &mut UnixStream, request: Value) {
    let bytes = serde_json::to_vec(&request).unwrap();
    stream
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .unwrap();
    stream.write_all(&bytes).unwrap();
    stream.flush().unwrap();
}

fn receive(stream: &mut UnixStream) -> Value {
    let mut len = [0; 4];
    stream.read_exact(&mut len).unwrap();
    let mut bytes = vec![0; u32::from_be_bytes(len) as usize];
    stream.read_exact(&mut bytes).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn ping(stream: &mut UnixStream, name: &str) {
    send(stream, json!({"version":1,"op":"ping"}));
    let event = receive(stream);
    assert_eq!(event["event"], "ready");
    assert_eq!(event["service"], name);
}

#[test]
fn one_real_daemon_handles_multiple_sessions_and_generates_workspace() {
    let service = Service::start("gen", env!("CARGO_BIN_EXE_yog-generator"));
    let root = service.dir.join("project");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("yog.toml"),
        "[mod]\nid = \"worker-probe\"\nname = \"Worker probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(root.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
    let mut stream = service.connect();
    ping(&mut stream, "yog-generator");
    send(
        &mut stream,
        json!({"version":1,"op":"run","id":9,"cwd":root,"args":["workspace","--json"]}),
    );
    assert_eq!(receive(&mut stream)["event"], "started");
    let mut stdout = Vec::new();
    loop {
        let event = receive(&mut stream);
        match event["event"].as_str().unwrap() {
            "output" if event["stream"] == "stdout" => stdout.extend(
                event["bytes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|b| b.as_u64().unwrap() as u8),
            ),
            "output" => (),
            "finished" => {
                assert_eq!(event["id"], 9);
                assert_eq!(event["code"], 0, "{event}");
                break;
            }
            _ => panic!("{event}"),
        }
    }
    let output: Value = serde_json::from_slice(&stdout).unwrap();
    assert!(PathBuf::from(output["manifestPath"].as_str().unwrap()).is_file());
    ping(&mut stream, "yog-generator");
    // A second independent client sees the same live server.
    ping(&mut service.connect(), "yog-generator");
    // Reject commands from the wrong worker rather than executing them.
    send(
        &mut stream,
        json!({"version":1,"op":"run","id":10,"cwd":root,"args":["build"]}),
    );
    assert_eq!(receive(&mut stream)["event"], "error");
    ping(&mut stream, "yog-generator");
}

#[test]
fn protocol_version_and_frame_errors_do_not_kill_daemon() {
    let service = Service::start("compiler", env!("CARGO_BIN_EXE_yog-compiler"));
    let mut stream = service.connect();
    send(&mut stream, json!({"version":999,"op":"ping"}));
    assert_eq!(receive(&mut stream)["event"], "error");
    let mut malformed = service.connect();
    malformed.write_all(&u32::MAX.to_be_bytes()).unwrap();
    drop(malformed);
    ping(&mut service.connect(), "yog-compiler");
}

#[test]
fn supervised_profile_reuses_three_daemons_and_stops_intentionally() {
    let dir = std::env::temp_dir().join(format!("yog-supervised-profile-{}", std::process::id()));
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("yog.toml"),
        "[mod]\nid = \"worker-profile\"\nname = \"Worker profile\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
    let exe = env!("CARGO_BIN_EXE_yog");
    let run = |args: &[&str]| {
        Command::new(exe)
            .current_dir(&dir)
            .env("YOG_HOME", dir.join("home"))
            .env_remove("YOG_PRODUCT_ID")
            .args(args)
            .output()
            .unwrap()
    };
    struct Stop {
        exe: String,
        dir: PathBuf,
    }
    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = Command::new(&self.exe)
                .current_dir(&self.dir)
                .env("YOG_HOME", self.dir.join("home"))
                .env_remove("YOG_PRODUCT_ID")
                .args(["services", "stop"])
                .output();
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
    let _stop = Stop {
        exe: exe.into(),
        dir: dir.clone(),
    };
    let output = run(&["services", "start"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let status = run(&["services", "status", "--json", "--require-ready"]);
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let first: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(first["services"].as_array().unwrap().len(), 3);
    for _ in 0..2 {
        let output = run(&["generate", "--daemon", "workspace", "--json"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let manifest: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(PathBuf::from(manifest["manifestPath"].as_str().unwrap()).is_file());
    }
    fs::write(
        dir.join("CellState.ys"),
        include_str!("../../yog-script-build/tests/fixtures/native_records/CellState.ys"),
    )
    .unwrap();
    let generated = run(&["generate", "--daemon", "script", "CellState.ys"]);
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    fs::write(dir.join("CellState.g.rs"), generated.stdout).unwrap();
    fs::remove_file(dir.join("CellState.ys")).unwrap();
    let compiled = run(&[
        "compile",
        "--daemon",
        "native",
        "CellState.g.rs",
        "--out",
        "libcell.rlib",
        "--crate-name",
        "cell",
    ]);
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(dir.join("libcell.rlib").is_file());
    let status = run(&["services", "status", "--json", "--require-ready"]);
    let second: Value = serde_json::from_slice(&status.stdout).unwrap();
    for service in first["services"].as_array().unwrap() {
        let current = second["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["service"] == service["service"])
            .unwrap();
        assert_eq!(service["pid"], current["pid"]);
    }
    assert!(run(&["services", "stop"]).status.success());
    assert!(
        !run(&["services", "status", "--json", "--require-ready"])
            .status
            .success()
    );
}
