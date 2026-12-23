//! Black-box tests of the executable, without going through the compatibility CLI.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

const ANALYZER: &str = env!("CARGO_BIN_EXE_yog-script-analyzer");

#[test]
fn version_reports_the_independently_installable_binary() {
    let output = Command::new(ANALYZER).arg("--version").output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        std::str::from_utf8(&output.stdout).unwrap().trim(),
        concat!("yog-script-analyzer ", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}

fn response(output: &mut impl BufRead, id: u32) -> Value {
    loop {
        let msg = read_frame(output).unwrap().unwrap();
        if msg.get("id").is_some() {
            assert_eq!(msg["id"], id);
            assert!(msg.get("error").is_none(), "{msg}");
            return msg["result"].clone();
        }
        assert_eq!(msg["method"], "textDocument/publishDiagnostics");
    }
}

#[test]
fn direct_stdio_preserves_protocol_and_unsaved_document_analysis() {
    let uri = url::Url::from_file_path(std::env::temp_dir().join("analyzer-standalone.ys"))
        .unwrap()
        .to_string();
    let source = "/// Returns the value.\ni32 Read(i32 value) => value;\ni32 Use() => Read(3);";
    let mut child = Command::new(ANALYZER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let init = response(&mut output, 1);
    assert_eq!(init["serverInfo"]["name"], "Yog Script");
    assert_eq!(init["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(init["capabilities"]["positionEncoding"], "utf-16");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":uri},"position":{"line":2,"character":14}}})).unwrap();
    let hover = response(&mut output, 2);
    assert!(hover.to_string().contains("Returns the value."), "{hover}");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert!(response(&mut output, 3).is_null());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    input.flush().unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn direct_stdio_completes_unqualified_view_model_members_while_typing() {
    let uri =
        url::Url::from_file_path(std::env::temp_dir().join("analyzer-completion-view-model.ys"))
            .unwrap()
            .to_string();
    let mut child = Command::new(ANALYZER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    response(&mut output, 1);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    let prefix = "class PortViewModel { public string Label; void Open() { ";
    for (version, partial) in [(1, "l"), (2, "la"), (3, "lab")] {
        let source = format!("{prefix}{partial}; }} }}");
        if version == 1 {
            write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":version,"text":source}}})).unwrap();
        } else {
            write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":version},"contentChanges":[{"text":source}]}})).unwrap();
        }
        let id = version + 1;
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/completion","params":{"textDocument":{"uri":uri},"position":{"line":0,"character":prefix.len()+partial.len()}}})).unwrap();
        let result = response(&mut output, id);
        let items = result
            .as_array()
            .or_else(|| result.get("items").and_then(Value::as_array))
            .unwrap();
        let item = items
            .iter()
            .find(|item| item["label"] == "Label")
            .unwrap_or_else(|| panic!("{result}"));
        assert_eq!(item["textEdit"]["newText"], "Label");
        assert_eq!(
            item["textEdit"]["range"]["start"]["character"],
            prefix.len()
        );
        assert_eq!(
            item["textEdit"]["range"]["end"]["character"],
            prefix.len() + partial.len()
        );
    }
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":5,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert!(response(&mut output, 5).is_null());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    input.flush().unwrap();
    assert!(child.wait().unwrap().success());
}
