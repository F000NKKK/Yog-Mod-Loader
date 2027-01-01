//! Calls use exact overloads and current buffers across a real LSP session.

use std::io::BufReader;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

const OPEN: &str = concat!(
    "i32 Use() => /* 💡 */ Reader.Read(3);\n",
    "i32 Pair() => Reader.Read(3,4);\n",
    "void Group() { Func<i32,i32> reader = Reader.Read; }"
);
const READER: &str = "class Reader { public static i32 Read(i32 value) => value; public static i32 Read(i32 a, i32 b) => a+b; }";
const CLOSED: &str = "i32 Closed() => Reader.Read(5);";

struct Client {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u64,
}

impl Client {
    fn start() -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = process.stdin.take().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let mut client = Self {
            process,
            input,
            output,
            id: 0,
        };
        let initialized = client.request("initialize", json!({"capabilities":{}}));
        assert_eq!(initialized["capabilities"]["callHierarchyProvider"], true);
        client
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        write_frame(
            &mut self.input,
            &json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}),
        )
        .unwrap();
        loop {
            let response = read_frame(&mut self.output).unwrap().unwrap();
            if response["id"] == self.id {
                assert!(response.get("error").is_none(), "{response}");
                return response["result"].clone();
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        write_frame(
            &mut self.input,
            &json!({"jsonrpc":"2.0","method":method,"params":params}),
        )
        .unwrap();
    }

    fn close(mut self) {
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        assert!(self.process.wait().unwrap().success());
    }
}

fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

fn prepare(client: &mut Client, uri: &str) -> Value {
    let at = OPEN[..OPEN.find("Read(3)").unwrap()].encode_utf16().count();
    let prepared = client.request(
        "textDocument/prepareCallHierarchy",
        json!({"textDocument":{"uri":uri},"position":{"line":0,"character":at}}),
    );
    assert_eq!(prepared.as_array().unwrap().len(), 1);
    prepared[0].clone()
}

fn prove_calls(client: &mut Client, target: &Value, caller: &str, reader: &str, closed: &str) {
    assert_eq!(target["name"], "Read");
    assert_eq!(target["uri"], reader);
    let incoming = client.request("callHierarchy/incomingCalls", json!({"item":target}));
    let rows = incoming.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{incoming}");
    let use_row = rows
        .iter()
        .find(|row| row["from"]["uri"] == caller)
        .unwrap();
    assert_eq!(use_row["from"]["name"], "Use");
    let character = OPEN[..OPEN.find("Read(3)").unwrap()].encode_utf16().count();
    let expected = json!([{"start":{"line":0,"character":character},"end":{"line":0,"character":character+4}}]);
    assert_eq!(use_row["fromRanges"], expected);
    assert!(
        rows.iter()
            .any(|row| row["from"]["uri"] == closed && row["from"]["name"] == "Closed")
    );
    let outgoing = client.request(
        "callHierarchy/outgoingCalls",
        json!({"item":use_row["from"]}),
    );
    assert_eq!(outgoing.as_array().unwrap().len(), 1);
    assert_eq!(outgoing[0]["to"]["uri"], reader);
    assert_eq!(
        outgoing[0]["to"]["selectionRange"],
        target["selectionRange"]
    );
    assert_eq!(outgoing[0]["fromRanges"], expected);
}

fn prove_stale(client: &mut Client, root: &Path, caller: &str, target: &Value) {
    let mut forged = target.clone();
    forged["uri"] = json!(file_uri(&root.join("outside.ys")));
    assert!(
        client
            .request("callHierarchy/incomingCalls", json!({"item":forged}))
            .is_null()
    );
    // A cached graph cannot outlive an observed macro input, even when
    // all .ys paths, source texts and the manifest are unchanged.
    std::fs::write(root.join("src/help.txt"), "new").unwrap();
    assert!(
        client
            .request("callHierarchy/incomingCalls", json!({"item":target}))
            .is_null()
    );
    let target = &prepare(client, caller);
    std::fs::write(root.join("src/Closed.ys"), "i32 Closed() => 5;").unwrap();
    assert!(
        client
            .request("callHierarchy/incomingCalls", json!({"item":target}))
            .is_null()
    );
    let fresh = prepare(client, caller);
    assert!(
        client
            .request("callHierarchy/incomingCalls", json!({"item":target}))
            .is_null()
    );
    std::fs::write(root.join("yog.toml"), "\n").unwrap();
    assert!(
        client
            .request("callHierarchy/incomingCalls", json!({"item":fresh}))
            .is_null()
    );
}

#[test]
fn stdio_call_hierarchy_overloads_closed_files_utf16_and_stale_generation() {
    let root = std::env::temp_dir().join(format!("yog-call-hierarchy-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    std::fs::write(src.join("Reader.ys"), READER).unwrap();
    std::fs::write(src.join("Closed.ys"), CLOSED).unwrap();
    std::fs::write(
        src.join("Include.ys"),
        "string Help() => include_str!(\"help.txt\");",
    )
    .unwrap();
    std::fs::write(src.join("help.txt"), "old").unwrap();
    std::fs::write(src.join("Caller.ys"), "i32 Stale() => Reader.Read(3,4);").unwrap();
    let caller = file_uri(&src.join("Caller.ys"));
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":caller,"languageId":"yog-script","version":1,"text":OPEN}}),
    );
    let target = prepare(&mut client, &caller);
    prove_calls(
        &mut client,
        &target,
        &caller,
        &file_uri(&src.join("Reader.ys")),
        &file_uri(&src.join("Closed.ys")),
    );
    prove_stale(&mut client, &root, &caller, &target);
    client.close();
    std::fs::remove_dir_all(&root).unwrap();
}
