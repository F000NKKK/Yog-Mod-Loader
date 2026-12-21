//! F2 refactoring through the real stdio server takes only resolved local edits.

use std::{
    io::BufReader,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

struct Client {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    uri: String,
    id: u32,
}

impl Client {
    fn new(versioned: bool, text: &str) -> Self {
        let uri = url::Url::from_file_path(std::env::temp_dir().join("not-written-rename.ys"))
            .unwrap()
            .to_string();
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
            uri,
            id: 0,
        };
        let response = client.request(
            "initialize",
            json!({"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":versioned}}}}),
        );
        assert_eq!(
            response["result"]["capabilities"]["renameProvider"]["prepareProvider"],
            true
        );
        client.notify("textDocument/didOpen", json!({"textDocument":{"uri":client.uri,"languageId":"yog-script","version":1,"text":text}}));
        client
    }

    fn notify(&mut self, method: &str, params: Value) {
        write_frame(
            &mut self.input,
            &json!({"jsonrpc":"2.0","method":method,"params":params}),
        )
        .unwrap();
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
                return response;
            }
            assert_eq!(response["method"], "textDocument/publishDiagnostics");
        }
    }
    fn at(&self, line: u32, character: u32) -> Value {
        json!({"textDocument":{"uri":self.uri},"position":{"line":line,"character":character}})
    }
    fn rename(&mut self, line: u32, character: u32, name: &str) -> Value {
        let mut params = self.at(line, character);
        params["newName"] = json!(name);
        self.request("textDocument/rename", params)
    }
    fn close(mut self) {
        assert!(self.request("shutdown", Value::Null)["result"].is_null());
        self.notify("exit", Value::Null);
        assert!(self.process.wait().unwrap().success());
    }
}

#[test]
fn versioned_workspace_edit_uses_unsaved_utf16_ranges_and_only_the_selected_scope() {
    let source =
        "i32 One() { let count = 1; return count; }\ni32 Two() { let count = 2; return count; }";
    let mut client = Client::new(true, source);
    let response = client.request("textDocument/prepareRename", client.at(0, 17));
    assert_eq!(response["result"]["placeholder"], "count");
    // A surrogate pair in a comment must not shift the identifier by bytes.
    let changed = format!("/* 💡 */ {source}");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument":{"uri":client.uri,"version":2},"contentChanges":[{"text":changed}]}),
    );
    let response = client.rename(0, 26, "данные");
    let edit = &response["result"]["documentChanges"][0];
    assert_eq!(edit["textDocument"], json!({"uri":client.uri,"version":2}));
    let edits = edit["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(
        edits[0],
        json!({"range":{"start":{"line":0,"character":25},"end":{"line":0,"character":30}},"newText":"данные"})
    );
    assert_eq!(edits[1]["range"]["start"]["line"], 0);
    client.close();
}

#[test]
fn collisions_and_named_parameters_do_not_return_a_partial_edit() {
    let source = "i32 One(i32 arg) { let left = arg; let right = 2; return left + right; }";
    let mut client = Client::new(false, source);
    assert!(client.request("textDocument/prepareRename", client.at(0, 13))["result"].is_null());
    let response = client.rename(0, 24, "right");
    assert_eq!(response["error"]["code"], -32803);
    assert!(response.get("result").is_none());
    let response = client.rename(0, 24, "safe");
    let edits = response["result"]["changes"][client.uri.as_str()]
        .as_array()
        .unwrap();
    assert_eq!(edits.len(), 2);
    assert!(edits.iter().all(|edit| edit["newText"] == "safe"));
    client.close();
}
