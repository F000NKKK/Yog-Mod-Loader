use std::io::{BufReader, Write};
use std::process::{Command, Stdio};

use lsp_types::{SemanticTokens, Url};
use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

#[test]
fn stdio_colors_unsaved_script_and_updates_exact_utf16_ranges() {
    let source = "enum Mode { Idle, Active }\r\nclass Reader {\r\n    /// Adds **one**.\r\n    public static i32 Read(i32 value) => value;\r\n}\r\ni32 Use() => Reader.Read(3);\r\nconst i32 Limit = 42;";
    let edited = r#"enum Mode { Idle, Active }
class Reader {
    /// Adds **one**.
    public static i32 Read(i32 value) => value;
}
i32 Use() { string s = "💡"; return Reader.Read(3); }
const i32 Limit = 42;"#;
    let uri = Url::from_file_path(std::env::temp_dir().join("not-written # семантика.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"textDocument":{"signatureHelp":{"signatureInformation":{"parameterInformation":{"labelOffsetSupport":true}}}}}}}),
    )
    .unwrap();
    let response = reply(&mut output);
    let caps = &response["result"]["capabilities"];
    assert_eq!(caps["positionEncoding"], "utf-16");
    assert_eq!(
        caps["signatureHelpProvider"]["triggerCharacters"],
        json!(["(", ","])
    );
    let legend = caps["semanticTokensProvider"]["legend"]["tokenTypes"]
        .as_array()
        .unwrap();
    let document = || json!({"uri":uri});
    let notify = |input: &mut _, method: &str, params: Value| {
        write_frame(
            input,
            &json!({"jsonrpc":"2.0","method":method,"params":params}),
        )
        .unwrap();
    };
    notify(&mut input, "initialized", json!({}));
    notify(
        &mut input,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}),
    );
    let mut tokens = |input: &mut _, id: i32| {
        write_frame(input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/semanticTokens/full","params":{"textDocument":document()}})).unwrap();
        let reply = reply(&mut output);
        assert_eq!(reply["id"], id);
        reply["result"].clone()
    };
    for (index, text) in [source, edited].into_iter().enumerate() {
        if index != 0 {
            notify(
                &mut input,
                "textDocument/didChange",
                json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":text}]}),
            );
        }
        let result: SemanticTokens =
            serde_json::from_value(tokens(&mut input, 2 + index as i32)).unwrap();
        let marks = decode_marks(text, &result, legend);
        assert!(marks.contains(&(0, "Mode".into(), "enum".into())));
        assert!(marks.contains(&(0, "Idle".into(), "enumMember".into())));
        assert!(marks.contains(&(5, "Reader".into(), "type".into())));
        assert!(marks.contains(&(5, "Read".into(), "method".into())));
        assert!(marks.contains(&(6, "Limit".into(), "constant".into())));
    }
    let row = edited.lines().nth(5).unwrap();
    let column = row[..row.find("Reader.Read").unwrap() + "Reader.".len()]
        .encode_utf16()
        .count();
    let at = json!({"textDocument":document(),"position":{"line":5,"character":column}});
    for (id, method) in [(4, "textDocument/hover"), (5, "textDocument/definition")] {
        write_frame(
            &mut input,
            &json!({"jsonrpc":"2.0","id":id,"method":method,"params":at}),
        )
        .unwrap();
        let reply = reply(&mut output);
        assert_eq!(reply["id"], id);
        let result = &reply["result"];
        match id {
            4 => {
                let value = result["contents"]["value"].as_str().unwrap();
                assert!(value.contains("public static i32 Read(i32 value)"));
                assert!(value.contains("Adds **one**."));
            }
            5 => {
                assert_eq!(result["uri"], json!(uri));
                assert_eq!(result["range"]["start"], json!({"line":3,"character":22}));
                assert_eq!(result["range"]["end"], json!({"line":3,"character":26}));
            }
            _ => unreachable!(),
        }
    }
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":6,"method":"textDocument/completion","params":{
            "textDocument":document(),"position":{"line":5,"character":column + 2}
        }}),
    )
    .unwrap();
    let completion = reply(&mut output);
    assert_eq!(completion["id"], 6);
    let read = completion["result"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["label"] == "Read")
        .unwrap();
    assert_eq!(
        read["textEdit"],
        json!({
            "range":{"start":{"line":5,"character":column},"end":{"line":5,"character":column + 4}},
            "newText":"Read"
        })
    );
    notify(
        &mut input,
        "textDocument/didChange",
        json!({
            "textDocument":{"uri":uri,"version":3},
            "contentChanges":[{"text":r#"i32 Broken() { string s = "💡"; return Missing; }"#}]
        }),
    );
    let diagnostics = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(diagnostics["method"], "textDocument/publishDiagnostics");
    assert_eq!(diagnostics["params"]["uri"], json!(uri));
    assert_eq!(diagnostics["params"]["version"], 3);
    let diagnostics = diagnostics["params"]["diagnostics"].as_array().unwrap();
    let missing = diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic["message"]
                .as_str()
                .is_some_and(|text| text.contains("Missing"))
        })
        .unwrap();
    assert_eq!(missing["severity"], 1);
    let broken = r#"i32 Broken() { string s = "💡"; return Missing; }"#;
    let column = broken[..broken.find("Missing").unwrap()]
        .encode_utf16()
        .count();
    assert_eq!(
        missing["range"]["start"],
        json!({"line":0,"character":column})
    );
    let input_text = "i32 Pair(i32 𝑙eft, i32 right) => 0;\ni32 Use() => Pair(1, );";
    notify(
        &mut input,
        "textDocument/didChange",
        json!({
            "textDocument":{"uri":uri,"version":4}, "contentChanges":[{"text":input_text}]
        }),
    );
    write_frame(
        &mut input,
        &json!({
            "jsonrpc":"2.0","id":9,"method":"textDocument/signatureHelp","params":{
                "textDocument":document(),"position":{"line":1,"character":20}
            }
        }),
    )
    .unwrap();
    let signature = reply(&mut output);
    assert_eq!(signature["id"], 9);
    let active = &signature["result"]["signatures"][0];
    assert_eq!(active["label"], "i32 Pair(i32 𝑙eft, i32 right)");
    assert_eq!(active["activeParameter"], 1);
    let begin = "i32 Pair(i32 𝑙eft, ".encode_utf16().count();
    let end = begin + "i32 right".len();
    assert_eq!(active["parameters"][1]["label"], json!([begin, end]));
    let ctor_text = concat!(
        "class Gear(string model, i32 teeth) {}\n",
        "Gear Make() => new Gear(\"M4\", ;",
    );
    notify(
        &mut input,
        "textDocument/didChange",
        json!({
            "textDocument":{"uri":uri,"version":5}, "contentChanges":[{"text":ctor_text}]
        }),
    );
    let ctor_row = ctor_text.lines().nth(1).unwrap();
    let position = ctor_row[..ctor_row.find(';').unwrap()]
        .encode_utf16()
        .count();
    write_frame(
        &mut input,
        &json!({
            "jsonrpc":"2.0","id":10,"method":"textDocument/signatureHelp","params":{
                "textDocument":document(),"position":{"line":1,"character":position}
            }
        }),
    )
    .unwrap();
    let ctor = reply(&mut output);
    assert_eq!(ctor["id"], 10);
    let ctor = &ctor["result"]["signatures"][0];
    assert_eq!(ctor["label"], "new Gear(string model, i32 teeth)");
    assert_eq!(ctor["activeParameter"], 1);
    notify(
        &mut input,
        "textDocument/didClose",
        json!({"textDocument":document()}),
    );
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":7,"method":"textDocument/semanticTokens/full","params":{"textDocument":document()}})).unwrap();
    assert_eq!(reply(&mut output)["result"], Value::Null);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":8,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 8);
    notify(&mut input, "exit", Value::Null);
    input.flush().unwrap();
    assert!(process.wait().unwrap().success());
}

fn reply(output: &mut impl std::io::BufRead) -> Value {
    loop {
        let message = read_frame(output).unwrap().unwrap();
        if message.get("id").is_some() {
            return message;
        }
        assert_eq!(message["method"], "textDocument/publishDiagnostics");
    }
}

fn decode_marks(
    source: &str,
    tokens: &SemanticTokens,
    legend: &[Value],
) -> Vec<(usize, String, String)> {
    let rows = source
        .lines()
        .map(|line| line.encode_utf16().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let (mut line, mut column) = (0, 0);
    tokens
        .data
        .iter()
        .map(|token| {
            if token.delta_line == 0 {
                column += token.delta_start as usize;
            } else {
                line += token.delta_line as usize;
                column = token.delta_start as usize;
            }
            let spelling =
                String::from_utf16(&rows[line][column..column + token.length as usize]).unwrap();
            (
                line,
                spelling,
                legend[token.token_type as usize].as_str().unwrap().into(),
            )
        })
        .collect()
}
