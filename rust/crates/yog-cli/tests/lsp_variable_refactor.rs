//! Variable code actions through the real stdio server and UTF-16 ranges.

use std::io::BufReader;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

const SOURCE: &str = "i32 Use(i32 value) { /* 💡 */ return value + 1; }";
const EXTRACTED: &str = "i32 Use(i32 value) { /* 💡 */ let result = value + 1; return result; }";

struct Client {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u64,
}

impl Client {
    fn start() -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_yog"))
            .arg("lsp")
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
        let initialized = client.request(
            "initialize",
            json!({"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":true}}}}),
        );
        let kinds = initialized["capabilities"]["codeActionProvider"]["codeActionKinds"]
            .as_array()
            .unwrap();
        assert!(
            kinds.contains(&json!("refactor.inline")) && kinds.contains(&json!("refactor.extract"))
        );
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

fn selection(text: &str, selected: &str) -> Value {
    let at = text.rfind(selected).unwrap();
    let start = text[..at].encode_utf16().count();
    let end = start + selected.encode_utf16().count();
    json!({"start":{"line":0,"character":start},"end":{"line":0,"character":end}})
}

fn actions(client: &mut Client, uri: &str, text: &str, selected: &str, kind: &str) -> Value {
    client.request("textDocument/codeAction", json!({"textDocument":{"uri":uri},"range":selection(text,selected),"context":{"diagnostics":[],"only":[kind]}}))
}

fn verify(action: &Value, uri: &str, kind: &str, version: u32, range: Value, replacement: &str) {
    assert_eq!(action.as_array().unwrap().len(), 1, "{action}");
    assert_eq!(action[0]["kind"], kind);
    assert_eq!(
        action[0]["edit"],
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":version},"edits":[{"range":range,"newText":replacement}]}]})
    );
}

#[test]
fn stdio_extract_inline_and_action_kind_filter() {
    let path = std::env::temp_dir().join(format!("yog-variable-action-{}.ys", std::process::id()));
    let uri = url::Url::from_file_path(path).unwrap().to_string();
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":SOURCE}}),
    );
    let result = actions(&mut client, &uri, SOURCE, "value + 1", "refactor.extract");
    let result = Value::Array(
        result
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["title"] == "Extract variable")
            .cloned()
            .collect(),
    );
    verify(
        &result,
        &uri,
        "refactor.extract",
        1,
        selection(SOURCE, "return value + 1;"),
        "let result = value + 1; return result;",
    );
    assert!(
        actions(&mut client, &uri, SOURCE, "value + 1", "quickfix")
            .as_array()
            .unwrap()
            .is_empty()
    );
    client.notify(
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":EXTRACTED}]}),
    );
    let result = actions(&mut client, &uri, EXTRACTED, "result", "refactor.inline");
    verify(
        &result,
        &uri,
        "refactor.inline",
        2,
        selection(EXTRACTED, "let result = value + 1; return result;"),
        "return value + 1;",
    );
    client.close();
}

#[test]
fn stdio_extract_method_with_explicit_scalar_parameter() {
    let path = std::env::temp_dir().join(format!("yog-method-action-{}.ys", std::process::id()));
    let uri = url::Url::from_file_path(path).unwrap().to_string();
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":SOURCE}}),
    );
    let result = actions(
        &mut client,
        &uri,
        SOURCE,
        "value + 1",
        "refactor.extract.function",
    );
    verify(
        &result,
        &uri,
        "refactor.extract.function",
        1,
        selection(SOURCE, "return value + 1;"),
        "i32 Extracted(i32 value) { return value + 1; } return Extracted(value);",
    );
    let changed = "i32 Use(i32 value) { /* 💡 */ i32 Extracted(i32 value) { return value + 1; } return Extracted(value); }";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":changed}]}),
    );
    let definition = client.request(
        "textDocument/definition",
        json!({"textDocument":{"uri":uri},"position":selection(changed,"Extracted")["start"]}),
    );
    let start = changed[..changed.find("Extracted").unwrap()]
        .encode_utf16()
        .count();
    let expected = json!({"start":{"line":0,"character":start},"end":{"line":0,"character":start+"Extracted".len()}});
    let target = definition
        .as_array()
        .and_then(|items| items.first())
        .unwrap_or(&definition);
    assert_eq!(target["uri"], uri, "{definition}");
    assert_eq!(target["range"], expected, "{definition}");
    client.close();
}
