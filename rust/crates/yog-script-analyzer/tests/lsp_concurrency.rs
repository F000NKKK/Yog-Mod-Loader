//! Exercise the real asynchronous stdio session across incomplete edits.

use std::{
    io::BufReader,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

#[test]
fn rapid_incomplete_edits_recover_all_editor_results_and_diagnostics() {
    let source = "/// Reads the value.\ni32 Read(i32 value) => value;\ni32 Use() => Read(3);";
    let uri = url::Url::from_file_path(std::env::temp_dir().join("rapid-editor.ys")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let (send, receive) = mpsc::channel();
    let reader = thread::spawn(move || {
        while let Some(frame) = read_frame(&mut output).unwrap() {
            if send.send(frame).is_err() {
                break;
            }
        }
    });
    let notify = |input: &mut _, method, params| {
        write_frame(
            input,
            &json!({"jsonrpc":"2.0","method":method,"params":params}),
        )
        .unwrap()
    };
    let request = |input: &mut _, id, method, params| {
        write_frame(
            input,
            &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
        )
        .unwrap()
    };
    request(&mut input, 1, "initialize", json!({"capabilities":{}}));
    assert_eq!(
        receive.recv_timeout(Duration::from_secs(5)).unwrap()["id"],
        1
    );
    notify(
        &mut input,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri.as_str(),"languageId":"yog-script","version":1,"text":source}}),
    );
    let document = json!({"textDocument":{"uri":uri.as_str()}});
    let methods = [
        ("textDocument/codeLens", document.clone()),
        ("textDocument/semanticTokens/full", document.clone()),
        (
            "textDocument/inlayHint",
            json!({"textDocument":{"uri":uri.as_str()},"range":{"start":{"line":0,"character":0},"end":{"line":2,"character":21}}}),
        ),
        (
            "textDocument/hover",
            json!({"textDocument":{"uri":uri.as_str()},"position":{"line":2,"character":14}}),
        ),
        (
            "textDocument/definition",
            json!({"textDocument":{"uri":uri.as_str()},"position":{"line":2,"character":14}}),
        ),
        (
            "textDocument/completion",
            json!({"textDocument":{"uri":uri.as_str()},"position":{"line":2,"character":14}}),
        ),
        (
            "textDocument/formatting",
            json!({"textDocument":{"uri":uri.as_str()},"options":{"tabSize":4,"insertSpaces":true}}),
        ),
        ("textDocument/documentSymbol", document),
    ];
    let mut id: i32 = 1;
    let latest_version = 12;
    let mut last_revision_ids = Vec::new();
    for version in 2..=latest_version {
        let text = if version == latest_version {
            source.to_owned()
        } else {
            format!("{source}\nclass Partial {{ public i32 Broken({version}")
        };
        notify(
            &mut input,
            "textDocument/didChange",
            json!({"textDocument":{"uri":uri.as_str(),"version":version},"contentChanges":[{"text":text}]}),
        );
        for (method, params) in &methods {
            id += 1;
            request(&mut input, id, *method, params.clone());
            if version == latest_version {
                last_revision_ids.push(id);
            }
        }
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut replies = std::collections::BTreeMap::new();
    let mut diagnosed = false;
    while replies.len() != (id - 1) as usize || !diagnosed {
        let msg = receive
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if let Some(id) = msg["id"].as_i64() {
            assert!(replies.insert(id, msg).is_none());
        } else if msg["method"] == "textDocument/publishDiagnostics"
            && msg["params"]["version"] == latest_version
        {
            assert_eq!(msg["params"]["diagnostics"], json!([]));
            diagnosed = true;
        }
    }
    for id in last_revision_ids {
        let result = &replies[&i64::from(id)];
        assert!(result.get("error").is_none(), "{result}");
        assert!(!result["result"].is_null(), "{result}");
    }
    let hover = &replies[&i64::from(id - 4)]["result"];
    assert!(hover.to_string().contains("Reads the value."));
    request(&mut input, id + 1, "shutdown", Value::Null);
    assert_eq!(
        receive.recv_timeout(Duration::from_secs(5)).unwrap()["id"],
        id + 1
    );
    notify(&mut input, "exit", Value::Null);
    assert!(child.wait().unwrap().success());
    reader.join().unwrap();
}
