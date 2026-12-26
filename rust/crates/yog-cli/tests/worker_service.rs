#![cfg(unix)]
mod support;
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
    let service = Service::start("gen", support::worker("yog-script-generator"));
    let root = service.dir.join("project");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("yog.toml"),
        "[mod]\nid = \"worker-probe\"\nname = \"Worker probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(root.join("src/lib.rs"), "pub fn value() -> u32 {42}").unwrap();
    let mut stream = service.connect();
    ping(&mut stream, "yog-script-generator");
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
    ping(&mut stream, "yog-script-generator");
    // A second independent client sees the same live server.
    ping(&mut service.connect(), "yog-script-generator");
    // Reject commands from the wrong worker rather than executing them.
    send(
        &mut stream,
        json!({"version":1,"op":"run","id":10,"cwd":root,"args":["build"]}),
    );
    assert_eq!(receive(&mut stream)["event"], "error");
    ping(&mut stream, "yog-script-generator");
}

#[test]
fn protocol_version_and_frame_errors_do_not_kill_daemon() {
    let service = Service::start("compiler", support::worker("yog-script-compiler"));
    let mut stream = service.connect();
    send(&mut stream, json!({"version":999,"op":"ping"}));
    assert_eq!(receive(&mut stream)["event"], "error");
    let mut malformed = service.connect();
    malformed.write_all(&u32::MAX.to_be_bytes()).unwrap();
    drop(malformed);
    ping(&mut service.connect(), "yog-script-compiler");
}

struct Bridge {
    child: Child,
    input: std::process::ChildStdin,
    replies: std::sync::mpsc::Receiver<Value>,
}

impl Bridge {
    fn open(exe: &str, dir: &std::path::Path) -> Self {
        let mut child = Command::new(exe)
            .current_dir(dir)
            .env("YOG_HOME", dir.join("home"))
            .env_remove("YOG_PRODUCT_ID")
            .args(["services", "lsp"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
        let (send, replies) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Some(frame) = read_lsp(&mut output) {
                if send.send(frame).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            input,
            replies,
        }
    }

    fn send(&mut self, frame: Value) {
        let body = serde_json::to_vec(&frame).unwrap();
        write!(self.input, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        self.input.write_all(&body).unwrap();
        self.input.flush().unwrap();
    }

    fn reply(&self, id: u64) -> Value {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let frame = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            if frame["id"] == id {
                return frame;
            }
        }
    }

    fn initialize(&mut self, dir: &std::path::Path) {
        self.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":format!("file://{}",dir.display()),"capabilities":{}}}));
        assert_eq!(
            self.reply(1)["result"]["capabilities"]["workspaceSymbolProvider"],
            true
        );
        self.send(json!({"jsonrpc":"2.0","method":"initialized","params":{}}));
    }

    fn check_document(&mut self, dir: &std::path::Path) {
        let uri = format!("file://{}/src/Probe.ys", dir.display());
        self.send(json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":"class FreshReader { i32 Read() => 3; }"}}}));
        self.send(json!({"jsonrpc":"2.0","id":2,"method":"workspace/symbol","params":{"query":"FreshReader.Read"}}));
        assert_eq!(self.reply(2)["result"][0]["name"], "Read");
    }

    fn exited(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.child.try_wait().unwrap().is_none() {
            assert!(
                Instant::now() < deadline,
                "LSP bridge did not exit on disconnect"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_lsp(reader: &mut impl std::io::BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let mut bytes = vec![0; length?];
    reader.read_exact(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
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
        let output = run(&["generate", "workspace", "--json"]);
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
        include_str!("fixtures/CellState.ys"),
    )
    .unwrap();
    let generated = run(&["generate", "script", "CellState.ys"]);
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    fs::write(dir.join("CellState.g.rs"), generated.stdout).unwrap();
    fs::remove_file(dir.join("CellState.ys")).unwrap();
    let compiled = run(&[
        "compile",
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
    let mut bridge = Bridge::open(exe, &dir);
    bridge.initialize(&dir);
    bridge.check_document(&dir);
    let analyzer = first["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["service"] == "yog-script-analyzer")
        .unwrap();
    let pid = analyzer["pid"].as_u64().unwrap() as i32;
    // SAFETY: this PID belongs to the isolated supervisor created above.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
    // Keep the editor's stdin open: daemon death must still close the adapter.
    bridge.exited();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let status: Value = serde_json::from_slice(&run(&["services", "status"]).stdout).unwrap();
        let current = status["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["service"] == "yog-script-analyzer")
            .unwrap();
        if current["event"] == "ready" && current["generation"] == 2 {
            assert_ne!(current["pid"], analyzer["pid"]);
            for worker in ["yog-script-generator", "yog-script-compiler"] {
                let previous = first["services"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|e| e["service"] == worker)
                    .unwrap();
                let now = status["services"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|e| e["service"] == worker)
                    .unwrap();
                assert_eq!(previous["pid"], now["pid"]);
            }
            break;
        }
        assert!(Instant::now() < deadline, "analyzer did not recover");
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut fresh = Bridge::open(exe, &dir);
    fresh.initialize(&dir);
    fresh.check_document(&dir);
    fresh.send(json!({"jsonrpc":"2.0","id":3,"method":"shutdown"}));
    assert_eq!(fresh.reply(3)["id"], 3);
    fresh.send(json!({"jsonrpc":"2.0","method":"exit"}));
    fresh.exited();
    assert!(run(&["services", "stop"]).status.success());
    assert!(
        !run(&["services", "status", "--json", "--require-ready"])
            .status
            .success()
    );
}

#[test]
fn script_first_stdio_session_generates_valid_yui_bindings_without_rust_preparation() {
    let dir = std::env::temp_dir().join(format!("yog-script-first-ui-{}", std::process::id()));
    fs::create_dir_all(dir.join("src")).unwrap();
    let exe = env!("CARGO_BIN_EXE_yog");
    struct Cleanup<'a> {
        exe: &'a str,
        root: &'a std::path::Path,
    }
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = Command::new(self.exe)
                .current_dir(self.root)
                .env("YOG_HOME", self.root.join("home"))
                .env_remove("YOG_PRODUCT_ID")
                .args(["services", "stop"])
                .output();
            let _ = fs::remove_dir_all(self.root);
        }
    }
    let _cleanup = Cleanup { exe, root: &dir };
    fs::write(
        dir.join("yog.toml"),
        "[mod]\nid = \"script-first\"\nname = \"Script first\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    // An invalid screen must not prevent the next valid one from generating.
    fs::write(dir.join("src/A-invalid.yui"), "<Screen").unwrap();
    fs::write(dir.join("src/Panel.yui"),
        r#"<Screen id="script-first:panel" x:Class="PanelView" x:ViewModel="PanelModel" width="160" height="90"><Label text="{x:Bind Text}"/></Screen>"#).unwrap();
    fs::write(dir.join("src/PanelModel.ys"),
        r#"public sealed class PanelModel { public string Text { get; set; } = ""; public bool Load(string text) { Text = text; return true; } }"#).unwrap();
    let source = r#"public class PanelView {
        private readonly PanelModel _model;
        public PanelView(PanelModel model) { _model = move model; }
        public static bool Load(string text) {
            let mut model = PanelViewHost.Model;
            return model.Load(text);
        }
    }"#;
    let path = dir.join("src/PanelView.ys");
    fs::write(&path, source).unwrap();
    assert!(!dir.join("obj/generated").exists());
    let mut bridge = Bridge::open(exe, &dir);
    bridge.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":format!("file://{}",dir.display()),"capabilities":{}}}));
    let initialized = bridge.reply(1);
    let method_index =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap()
            .iter()
            .position(|t| t == "method")
            .unwrap();
    bridge.send(json!({"jsonrpc":"2.0","method":"initialized","params":{}}));
    // No Rust workspace preparation or build preceded the script LSP.
    assert!(dir.join("obj/generated").is_dir());
    assert!(!dir.join("obj/Cargo.toml").exists());
    let mut generated = fs::read_dir(dir.join("obj/generated")).unwrap();
    assert!(generated.any(|entry| {
        entry
            .unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "ys")
    }));
    let uri = format!("file://{}", path.display());
    bridge.send(json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}}));
    bridge.send(json!({"jsonrpc":"2.0","id":2,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}}));
    let semantic = bridge.reply(2);
    let tokens = semantic["result"]["data"].as_array().unwrap();
    let (tokens, remainder) = tokens.as_chunks::<5>();
    assert!(remainder.is_empty(), "incomplete semantic token record");
    let mut line = 0;
    let mut col = 0;
    let expected = source.lines().nth(5).unwrap().find(".Load").unwrap() + 1;
    let mut found = false;
    for t in tokens {
        let dl = t[0].as_u64().unwrap() as usize;
        let dc = t[1].as_u64().unwrap() as usize;
        line += dl;
        col = if dl == 0 { col + dc } else { dc };
        if line == 5 && col == expected && t[2] == 4 && t[3] == method_index {
            found = true;
        }
    }
    assert!(
        found,
        "model.Load must be marked by the actual generated host"
    );
    bridge.send(json!({"jsonrpc":"2.0","id":3,"method":"shutdown"}));
    assert_eq!(bridge.reply(3)["id"], 3);
    bridge.send(json!({"jsonrpc":"2.0","method":"exit"}));
    bridge.exited();
    assert_eq!(fs::read_to_string(path).unwrap(), source);
}
