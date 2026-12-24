//! A sibling overlay changes reference counts without editing the declaration.

use std::{
    io::BufReader,
    process::{Command, Stdio},
};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

#[test]
fn sibling_edits_refresh_reference_lenses() {
    let dir = std::env::temp_dir().join(format!("yog-lenses-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("yog.toml"), "").unwrap();
    let library = url::Url::from_file_path(dir.join("src/Library.ys")).unwrap();
    let caller = url::Url::from_file_path(dir.join("src/Caller.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"workspace":{"codeLens":{"refreshSupport":true}}}}})).unwrap();
    assert_eq!(
        next(&mut output)["result"]["capabilities"]["codeLensProvider"]["resolveProvider"],
        false
    );
    let send = |input: &mut _, method: &str, params: Value| {
        write_frame(
            input,
            &json!({"jsonrpc":"2.0","method":method,"params":params}),
        )
        .unwrap();
    };
    send(
        &mut input,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":library.as_str(),"languageId":"yog-script","version":1,"text":"namespace Example; public class Reader { public static i32 Read(i32 value) => value; }"}}),
    );
    assert_eq!(
        count(&mut input, &mut output, library.as_str(), 2, false),
        0
    );
    send(
        &mut input,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":caller.as_str(),"languageId":"yog-script","version":1,"text":"using Example; i32 Use() => Reader.Read(3);"}}),
    );
    assert_eq!(count(&mut input, &mut output, library.as_str(), 3, true), 1);
    send(
        &mut input,
        "textDocument/didChange",
        json!({"textDocument":{"uri":caller.as_str(),"version":2},"contentChanges":[{"text":"using Example; i32 Use() => Reader.Read(3)+Reader.Read(4);"}]}),
    );
    assert_eq!(count(&mut input, &mut output, library.as_str(), 4, true), 2);
    send(
        &mut input,
        "textDocument/didClose",
        json!({"textDocument":{"uri":caller.as_str()}}),
    );
    assert_eq!(count(&mut input, &mut output, library.as_str(), 5, true), 0);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":6,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(next(&mut output)["id"], 6);
    send(&mut input, "exit", Value::Null);
    assert!(process.wait().unwrap().success());
    std::fs::remove_dir_all(dir).unwrap();
}

fn next(output: &mut impl std::io::BufRead) -> Value {
    loop {
        let message = read_frame(output).unwrap().unwrap();
        if message.get("id").is_some() {
            return message;
        }
        assert_eq!(message["method"], "textDocument/publishDiagnostics");
    }
}

fn count(
    input: &mut impl std::io::Write,
    output: &mut impl std::io::BufRead,
    uri: &str,
    id: u32,
    refresh: bool,
) -> u64 {
    write_frame(input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/codeLens","params":{"textDocument":{"uri":uri}}})).unwrap();
    // CodeLens need not wait for diagnostics and its workspace refresh.
    let mut response = None;
    let mut refreshed = !refresh;
    while response.is_none() || !refreshed {
        let message = next(output);
        if message["method"] == "workspace/codeLens/refresh" {
            assert!(!refreshed);
            write_frame(
                input,
                &json!({"jsonrpc":"2.0","id":message["id"],"result":null}),
            )
            .unwrap();
            refreshed = true;
        } else {
            assert_eq!(message["id"], id);
            assert!(response.replace(message).is_none());
        }
    }
    let response = response.unwrap();
    let lenses = response["result"].as_array().unwrap();
    let read = lenses
        .iter()
        .max_by_key(|lens| lens["range"]["start"]["character"].as_u64())
        .unwrap();
    read["command"]["arguments"][0].as_u64().unwrap()
}
