//! The standalone server only formats the exact block whose brace was typed.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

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
fn closing_brace_formats_only_its_matching_block() {
    let uri = url::Url::from_file_path(std::env::temp_dir().join("analyzer-brace.ys"))
        .unwrap()
        .to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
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
    assert_eq!(
        init["capabilities"]["documentOnTypeFormattingProvider"],
        json!({"firstTriggerCharacter":"}"})
    );
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    let source = "mod M {void F(){if(true){string s=\"💡}\"; /* } */ i32 X=1;}i32 Y=2;}i32 Z=3;}";
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    let at = |needle: &str| {
        source[..source.find(needle).unwrap() + needle.len()]
            .encode_utf16()
            .count()
    };
    let start = at("if(true)");
    let end = at("i32 X=1;}");
    for (id, ch, character) in [
        (2, "}", end),
        (3, ";", end),
        (4, "\n", end),
        (5, "}", at("💡}")),
        (6, "}", at("/* }")),
    ] {
        write_frame(&mut input,&json!({"jsonrpc":"2.0","id":id,"method":"textDocument/onTypeFormatting","params":{"textDocument":{"uri":uri},"position":{"line":0,"character":character},"ch":ch,"options":{"tabSize":4,"insertSpaces":true}}})).unwrap();
        let result = response(&mut output, id);
        if id == 2 {
            let edit = &result.as_array().unwrap()[0];
            assert_eq!(
                edit["range"],
                json!({"start":{"line":0,"character":start},"end":{"line":0,"character":end}})
            );
            let text = edit["newText"].as_str().unwrap();
            assert!(text.contains("i32 X = 1;"), "{text}");
            assert!(text.contains("\"💡}\""));
            assert!(text.contains("/* } */"));
            assert!(!text.contains("i32 Y"));
        } else {
            assert!(result.is_null(), "{result}");
        }
    }
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":"void F(){i32 X=1;}}"}]}})).unwrap();
    write_frame(&mut input,&json!({"jsonrpc":"2.0","id":7,"method":"textDocument/onTypeFormatting","params":{"textDocument":{"uri":uri},"position":{"line":0,"character":18},"ch":"}","options":{"tabSize":4,"insertSpaces":true}}})).unwrap();
    assert!(response(&mut output, 7).is_null());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":8,"method":"shutdown"}),
    )
    .unwrap();
    assert!(response(&mut output, 8).is_null());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(child.wait().unwrap().success());
}
