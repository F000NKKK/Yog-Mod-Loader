use std::io::{BufReader, Write};
use std::process::{Command, Stdio};

use lsp_types::{SemanticTokens, Uri};
use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

fn file_uri(path: impl AsRef<std::path::Path>) -> Option<Uri> {
    url::Url::from_file_path(path).ok()?.as_str().parse().ok()
}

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
    let uri = file_uri(std::env::temp_dir().join("not-written # семантика.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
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
    assert_eq!(
        response["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    let caps = &response["result"]["capabilities"];
    assert_eq!(caps["positionEncoding"], "utf-16");
    assert_eq!(caps["documentHighlightProvider"], true);
    assert_eq!(caps["referencesProvider"], true);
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
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":60,"method":"textDocument/documentHighlight","params":at}),
    )
    .unwrap();
    let highlights = reply(&mut output);
    assert_eq!(highlights["id"], 60);
    assert_eq!(
        highlights["result"],
        json!([
            {"range":{"start":{"line":3,"character":22},"end":{"line":3,"character":26}}},
            {"range":{"start":{"line":5,"character":column},"end":{"line":5,"character":column+4}}}
        ])
    );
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

#[test]
fn stdio_sibling_overlays_share_completion_hover_definition_signatures_and_diagnostics() {
    let dir = std::env::temp_dir().join(format!("yog-overlay-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("yog.toml"), "").unwrap();
    let library_path = dir.join("src/Reader.ys");
    std::fs::write(
        &library_path,
        "namespace Example; public class Reader { public static i32 Old() => 0; }",
    )
    .unwrap();
    let library = file_uri(&library_path).unwrap();
    let caller = file_uri(dir.join("src/Caller.ys")).unwrap();
    let disk_path = dir.join("src/Disk.ys");
    std::fs::write(
        &disk_path,
        "using Example; i32 Disk() => Reader.Read(7);\ni32 Stored() => Reader.Level;",
    )
    .unwrap();
    let disk = file_uri(&disk_path).unwrap();
    let source = "namespace Example; public class Reader {\n    /// First **overload**.\n    public static i32 Read(i32 value) => value;\n    /// Second overload.\n    public static i32 Read(i32 a, i32 b) => a+b;\n    /// Stored level.\n    public static i32 Level = 0;\n}";
    let call = "using Example; i32 Use() => Reader.Read(3);\ni32 Again() => Reader.Read(5);\ni32 Pair() => Reader.Read(3, 4);\ni32 Stored() => Reader.Level;";
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"textDocument":{"completion":{"completionItem":{"labelDetailsSupport":true}}},"workspace":{"semanticTokens":{"refreshSupport":true}}}}})).unwrap();
    let caps = reply(&mut output);
    assert_eq!(
        caps["result"]["capabilities"]["completionProvider"]["completionItem"]["labelDetailsSupport"],
        true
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
        json!({"textDocument":{"uri":caller,"languageId":"yog-script","version":1,"text":call}}),
    );
    let before = read_frame(&mut output).unwrap().unwrap();
    assert!(
        !before["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    send(
        &mut input,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":library,"languageId":"yog-script","version":1,"text":source}}),
    );
    let a = read_frame(&mut output).unwrap().unwrap();
    let b = read_frame(&mut output).unwrap().unwrap();
    let diag = [&a, &b]
        .into_iter()
        .find(|msg| msg["params"]["uri"] == json!(caller))
        .unwrap();
    assert_eq!(diag["params"]["diagnostics"], json!([]));
    let refresh = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(refresh["method"], "workspace/semanticTokens/refresh");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":refresh["id"],"result":null}),
    )
    .unwrap();
    let ask = |input: &mut _, output: &mut _, id: i32, method: &str, character: usize| {
        write_frame(input, &json!({"jsonrpc":"2.0","id":id,"method":method,"params":{"textDocument":{"uri":caller},"position":{"line":0,"character":character}}})).unwrap();
        let response = reply(output);
        assert_eq!(response["id"], id);
        response["result"].clone()
    };
    let pos = call.find(".Read").unwrap() + 1;
    let completions = ask(
        &mut input,
        &mut output,
        2,
        "textDocument/completion",
        pos + 2,
    );
    let reads: Vec<_> = completions
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["label"] == "Read")
        .collect();
    assert_eq!(reads.len(), 2, "{completions:#}");
    assert!(
        reads
            .iter()
            .any(|n| n["detail"] == "public static i32 Read(i32 value)"
                && n["documentation"]["value"] == "First **overload**."
                && n["labelDetails"]["detail"] == "(i32 value)")
    );
    assert!(
        reads
            .iter()
            .any(|n| n["detail"] == "public static i32 Read(i32 a, i32 b)"
                && n["documentation"]["value"] == "Second overload.")
    );
    let hover = ask(&mut input, &mut output, 3, "textDocument/hover", pos);
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("First **overload**.")
    );
    let definition = ask(&mut input, &mut output, 4, "textDocument/definition", pos);
    assert_eq!(definition["uri"], json!(library));
    assert_eq!(
        definition["range"],
        json!({"start":{"line":2,"character":22},"end":{"line":2,"character":26}})
    );
    let highlights = ask(
        &mut input,
        &mut output,
        61,
        "textDocument/documentHighlight",
        pos,
    );
    assert_eq!(
        highlights
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["range"]["start"]["line"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    for (id, include, selected, line, character) in [
        (62, true, &caller, 0, pos),
        (63, false, &caller, 0, pos),
        (64, true, &library, 2, 22),
    ] {
        write_frame(
            &mut input,
            &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/references","params":{
                "textDocument":{"uri":selected}, "position":{"line":line,"character":character},
                "context":{"includeDeclaration":include}
            }}),
        )
        .unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id);
        let items = response["result"].as_array().unwrap();
        assert_eq!(items.len(), if include { 4 } else { 3 }, "{items:?}");
        assert_eq!(
            items.iter().filter(|h| h["uri"] == json!(caller)).count(),
            2
        );
        assert_eq!(items.iter().filter(|h| h["uri"] == json!(disk)).count(), 1);
        assert_eq!(
            items.iter().filter(|h| h["uri"] == json!(library)).count(),
            usize::from(include)
        );
        assert!(
            items
                .iter()
                .all(|h| h["uri"] != json!(caller) || h["range"]["start"]["line"] != 2)
        );
    }
    // Type and method share the same receiver expression, but reference
    // queries must follow their independent declaration identities.
    let type_pos = call.find("Reader.Read").unwrap();
    let type_definition = ask(
        &mut input,
        &mut output,
        65,
        "textDocument/definition",
        type_pos,
    );
    assert_eq!(type_definition["uri"], json!(library));
    assert_eq!(
        type_definition["range"]["start"]["character"],
        source.find("Reader {").unwrap()
    );
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":66,"method":"textDocument/references","params":{
        "textDocument":{"uri":caller},"position":{"line":0,"character":type_pos},"context":{"includeDeclaration":true}
    }})).unwrap();
    let refs = reply(&mut output);
    assert_eq!(refs["result"].as_array().unwrap().len(), 7);
    let property = call.lines().nth(3).unwrap().find("Level").unwrap();
    for (id, method) in [
        (69, "textDocument/definition"),
        (70, "textDocument/hover"),
        (71, "textDocument/references"),
    ] {
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":method,"params":{
            "textDocument":{"uri":caller},"position":{"line":3,"character":property},"context":{"includeDeclaration":true}
        }})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id);
        let result = &response["result"];
        match method {
            "textDocument/definition" => {
                assert_eq!(result["uri"], json!(library));
                assert_eq!(result["range"]["start"]["line"], 6);
            }
            "textDocument/hover" => assert!(
                result["contents"]["value"]
                    .as_str()
                    .unwrap()
                    .contains("Stored level.")
            ),
            _ => {
                let locations = result.as_array().unwrap();
                assert_eq!(locations.len(), 3);
                assert!(
                    locations
                        .iter()
                        .any(|location| location["uri"] == json!(disk))
                );
            }
        }
    }
    // One CodeLens request contains zero and nonzero declaration counts,
    // from disk and both unsaved buffers, excluding the declaration itself.
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":72,"method":"textDocument/codeLens","params":{"textDocument":{"uri":library}}})).unwrap();
    let result = reply(&mut output);
    assert_eq!(result["id"], 72);
    let lenses = result["result"].as_array().unwrap();
    for (line, count) in [(0, 6), (2, 3), (4, 1), (6, 2)] {
        let lens = lenses
            .iter()
            .find(|l| l["range"]["start"]["line"] == line)
            .unwrap();
        assert_eq!(lens["command"]["command"], "substrate.findReferences");
        assert_eq!(lens["command"]["arguments"], json!([count]), "{lens:?}");
    }
    let signatures = ask(
        &mut input,
        &mut output,
        5,
        "textDocument/signatureHelp",
        pos + 5,
    );
    assert_eq!(signatures["signatures"].as_array().unwrap().len(), 2);
    let result = ask(
        &mut input,
        &mut output,
        6,
        "textDocument/semanticTokens/full",
        pos,
    );
    let tokens: SemanticTokens = serde_json::from_value(result).unwrap();
    let marks = decode_marks(
        call,
        &tokens,
        caps["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap(),
    );
    assert!(marks.contains(&(0, "Read".into(), "method".into())));
    send(
        &mut input,
        "textDocument/didChange",
        json!({"textDocument":{"uri":library,"version":2},"contentChanges":[{"text":"namespace Example; public class Reader {}"}]}),
    );
    let changed = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(changed["params"]["uri"], json!(caller));
    assert!(
        !changed["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        read_frame(&mut output).unwrap().unwrap()["params"]["version"],
        2
    );
    let refresh = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(refresh["method"], "workspace/semanticTokens/refresh");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":refresh["id"],"result":null}),
    )
    .unwrap();
    // Old document changes must not revert the newer analysis.
    send(
        &mut input,
        "textDocument/didChange",
        json!({"textDocument":{"uri":library,"version":1},"contentChanges":[{"text":source}]}),
    );
    let stale = ask(
        &mut input,
        &mut output,
        8,
        "textDocument/completion",
        pos + 2,
    );
    assert!(
        !stale
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["label"] == "Read")
    );
    // A formerly callable member is now a fieldless enum value. Keep its
    // semantic role and report the invalid call on the unchanged caller.
    send(
        &mut input,
        "textDocument/didChange",
        json!({"textDocument":{"uri":library,"version":3},"contentChanges":[{"text":"namespace Example; public enum Reader { Read, Other }"}]}),
    );
    let invalid = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(invalid["params"]["uri"], json!(caller));
    assert_eq!(invalid["params"]["version"], 1);
    let diagnostics = invalid["params"]["diagnostics"].as_array().unwrap();
    let error = diagnostics
        .iter()
        .find(|d| {
            d["message"]
                .as_str()
                .is_some_and(|m| m.contains("without parentheses"))
        })
        .unwrap();
    assert_eq!(error["severity"], 1);
    assert_eq!(
        error["range"],
        json!({"start":{"line":0,"character":pos},"end":{"line":0,"character":pos+4}})
    );
    assert_eq!(
        read_frame(&mut output).unwrap().unwrap()["params"]["version"],
        3
    );
    let refresh = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(refresh["method"], "workspace/semanticTokens/refresh");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":refresh["id"],"result":null}),
    )
    .unwrap();
    let result = ask(
        &mut input,
        &mut output,
        9,
        "textDocument/semanticTokens/full",
        pos,
    );
    let tokens: SemanticTokens = serde_json::from_value(result).unwrap();
    let marks = decode_marks(
        call,
        &tokens,
        caps["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap(),
    );
    assert!(marks.contains(&(0, "Reader".into(), "enum".into())));
    assert!(marks.contains(&(0, "Read".into(), "enumMember".into())));
    let case = ask(&mut input, &mut output, 67, "textDocument/definition", pos);
    assert_eq!(case["uri"], json!(library));
    assert_eq!(
        case["range"]["start"]["character"],
        "namespace Example; public enum Reader { ".len()
    );
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":68,"method":"textDocument/references","params":{
        "textDocument":{"uri":caller},"position":{"line":0,"character":pos},"context":{"includeDeclaration":true}
    }})).unwrap();
    let refs = reply(&mut output);
    assert_eq!(refs["result"].as_array().unwrap().len(), 5);
    send(
        &mut input,
        "textDocument/didChange",
        json!({"textDocument":{"uri":library,"version":4},"contentChanges":[{"text":source}]}),
    );
    let restored = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(restored["params"]["uri"], json!(caller));
    assert_eq!(restored["params"]["diagnostics"], json!([]));
    assert_eq!(
        read_frame(&mut output).unwrap().unwrap()["params"]["version"],
        4
    );
    let refresh = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(refresh["method"], "workspace/semanticTokens/refresh");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":refresh["id"],"result":null}),
    )
    .unwrap();
    send(
        &mut input,
        "textDocument/didClose",
        json!({"textDocument":{"uri":library}}),
    );
    // Clearing the just-closed document is immediate; the surviving caller
    // is rechecked in the background, before the workspace refresh.
    let closed = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(closed["params"]["uri"], json!(library));
    assert_eq!(closed["params"]["diagnostics"], json!([]));
    let caller_diagnostics = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(caller_diagnostics["params"]["uri"], json!(caller));
    assert!(
        !caller_diagnostics["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let refresh = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(refresh["method"], "workspace/semanticTokens/refresh");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":refresh["id"],"result":null}),
    )
    .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":7,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 7);
    send(&mut input, "exit", Value::Null);
    assert!(process.wait().unwrap().success());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stdio_inlay_hints_preserve_utf16_and_visible_range() {
    let uri = file_uri(std::env::temp_dir().join("not-written-inlay.ys")).unwrap();
    let text = "i32 Read(i32 count) => count;\ni32 Use() { string s = \"💡\"; let inferred = Read(3); return inferred; }";
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    assert_eq!(
        reply(&mut output)["result"]["capabilities"]["inlayHintProvider"]["resolveProvider"],
        false
    );
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":text}}})).unwrap();
    let row = text.lines().nth(1).unwrap();
    let end = row[..row.find("inferred").unwrap() + "inferred".len()]
        .encode_utf16()
        .count();
    let request = |input: &mut _, output: &mut _, id, line, end| {
        write_frame(input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/inlayHint","params":{"textDocument":{"uri":uri},"range":{"start":{"line":line,"character":0},"end":{"line":line,"character":end}}}})).unwrap();
        reply(output)["result"].clone()
    };
    assert_eq!(request(&mut input, &mut output, 2, 0, 15), json!([]));
    let hints = request(&mut input, &mut output, 3, 1, row.encode_utf16().count());
    assert_eq!(hints.as_array().unwrap().len(), 2);
    assert_eq!(hints[0]["position"], json!({"line":1,"character":end}));
    assert_eq!(hints[0]["label"], ": i32");
    assert_eq!(hints[0]["kind"], 1);
    let argument = row[..row.find("Read(3)").unwrap() + "Read(".len()]
        .encode_utf16()
        .count();
    assert_eq!(hints[1]["position"], json!({"line":1,"character":argument}));
    assert_eq!(hints[1]["label"], "count:");
    assert_eq!(hints[1]["kind"], 2);
    assert_eq!(hints[1]["paddingRight"], true);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":4,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["result"], Value::Null);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    input.flush().unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn attributes_use_real_lsp_legend_hover_completion_and_definition() {
    let source = r#"using Yog.Native;
/// A local test marker.
class Marker(string name) : Attribute {}
mod FabricationFeedback {
    [Service("yog:sound/play_to_player")]
    static extern bool PlayToPlayer(string player);
    [Provide("yog-vlsi:fabrication_feedback")]
    [Marker("test")]
    static bool Play(string player) => PlayToPlayer(player);
}"#;
    let uri = file_uri(std::env::temp_dir().join("attribute-lsp.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    write_frame(&mut input,&json!({"jsonrpc":"2.0","id":2,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
    let result: SemanticTokens =
        serde_json::from_value(reply(&mut output)["result"].clone()).unwrap();
    let marks = decode_marks(source, &result, legend);
    for (line, name) in [(4, "Service"), (6, "Provide"), (7, "Marker")] {
        assert!(
            marks.contains(&(line, name.into(), "decorator".into())),
            "{marks:?}"
        );
    }
    let mut request = |id, method, line, character| {
        write_frame(&mut input,&json!({"jsonrpc":"2.0","id":id,"method":method,"params":{"textDocument":{"uri":uri},"position":{"line":line,"character":character}}})).unwrap();
        reply(&mut output)["result"].clone()
    };
    let service = request(3, "textDocument/hover", 4, 6);
    let value = service["contents"]["value"].as_str().unwrap();
    assert!(
        value.contains("Service(string address)") && value.contains("call on the bus"),
        "{service}"
    );
    let marker = request(4, "textDocument/hover", 7, 6);
    assert!(
        marker["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("A local test marker")
    );
    assert_eq!(
        request(5, "textDocument/definition", 7, 6)["range"]["start"],
        json!({"line":2,"character":6})
    );
    assert!(request(6, "textDocument/definition", 4, 6).is_null());
    let completion = request(7, "textDocument/completion", 4, 8);
    let options = completion.as_array().unwrap();
    assert!(
        options
            .iter()
            .any(|option| option["label"] == "Service"
                && option["detail"] == "Service(string address)"),
        "{completion}"
    );
    let signature = request(8, "textDocument/signatureHelp", 4, 13);
    assert_eq!(
        signature["signatures"][0]["label"],
        "Service(string address)"
    );
    let broken = format!("{source}\nstatic bool Broken() {{ break; return true; }}");
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":broken}]}})).unwrap();
    write_frame(&mut input,&json!({"jsonrpc":"2.0","id":90,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
    let result: SemanticTokens =
        serde_json::from_value(reply(&mut output)["result"].clone()).unwrap();
    let marks = decode_marks(&broken, &result, legend);
    assert!(
        marks.contains(&(7, "Marker".into(), "decorator".into())),
        "{marks:?}"
    );
    assert!(
        marks.contains(&(4, "Service".into(), "decorator".into())),
        "{marks:?}"
    );
    write_frame(&mut input,&json!({"jsonrpc":"2.0","id":91,"method":"textDocument/hover","params":{"textDocument":{"uri":uri},"position":{"line":7,"character":6}}})).unwrap();
    let hover = reply(&mut output);
    assert!(
        hover["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("A local test marker")
    );
    write_frame(&mut input,&json!({"jsonrpc":"2.0","id":92,"method":"textDocument/definition","params":{"textDocument":{"uri":uri},"position":{"line":7,"character":6}}})).unwrap();
    assert_eq!(
        reply(&mut output)["result"]["range"]["start"],
        json!({"line":2,"character":6})
    );

    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":9,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 9);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    input.flush().unwrap();
    assert!(process.wait().unwrap().success());
}

#[test]
fn stdio_macros_use_server_legend_and_keep_authored_ranges_after_expansion() {
    let source = r#"/// Squares its argument.
macro Square { ($x:expr) => { $x * $x }; }
i32 Use() => Square!(3);
i32 Debug() => dbg!(4);
i32 Bad() => missing!(1);
"#;
    let uri = file_uri(std::env::temp_dir().join("macro-lsp.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
    let result: SemanticTokens =
        serde_json::from_value(reply(&mut output)["result"].clone()).unwrap();
    let marks = decode_marks(source, &result, legend);
    let macros: Vec<_> = marks
        .iter()
        .filter(|(_, _, kind)| kind == "macro")
        .collect();
    assert_eq!(macros.len(), 3, "{marks:?}");
    assert!(marks.contains(&(1, "Square".into(), "macro".into())));
    assert!(marks.contains(&(2, "Square".into(), "macro".into())));
    assert!(marks.contains(&(3, "dbg".into(), "macro".into())));
    let mut request = |id, method, line, character| {
        write_frame(&mut input,&json!({"jsonrpc":"2.0","id":id,"method":method,"params":{"textDocument":{"uri":uri},"position":{"line":line,"character":character}}})).unwrap();
        reply(&mut output)["result"].clone()
    };
    let hover = request(3, "textDocument/hover", 2, 14);
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("Squares its argument.")
    );
    let goto = request(4, "textDocument/definition", 2, 14);
    assert_eq!(goto["range"]["start"], json!({"line":1,"character":6}));
    let builtin = request(5, "textDocument/hover", 3, 16);
    assert!(
        builtin["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("Logs a value")
    );
    assert!(request(6, "textDocument/definition", 3, 16).is_null());
    let completion = request(7, "textDocument/completion", 2, 15);
    assert!(
        completion
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["label"] == "Square"
                && item["detail"] == "macro Square"
                && item["data"]["semanticTokenType"] == "macro"),
        "{completion}"
    );
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":8,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 8);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    input.flush().unwrap();
    assert!(process.wait().unwrap().success());
}

#[test]
fn local_function_completion_and_signature_use_the_lexical_declaration() {
    let source = concat!(
        "i32 Compute(i32 wrong) => wrong;\n",
        "i32 Outer() {\n",
        "    Func<i32> action = () => {\n",
        "        /* 🧪 */ let result = CompTypo;\n",
        "        /// Inner documentation.\n",
        "        i32 Compute(i32 left, i32 right) => left + right;\n",
        "        return Compute(1, 2);\n",
        "    };\n",
        "    return action();\n",
        "}\n",
    );
    let uri = file_uri(std::env::temp_dir().join("local-completion.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"textDocument":{"completion":{"completionItem":{"labelDetailsSupport":true}}}}}})).unwrap();
    assert_eq!(reply(&mut output)["id"], 1);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    let mut request = |id, method, line, character| {
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":method,"params":{"textDocument":{"uri":uri},"position":{"line":line,"character":character}}})).unwrap();
        reply(&mut output)["result"].clone()
    };
    let column = source
        .lines()
        .nth(3)
        .unwrap()
        .split("CompTypo")
        .next()
        .unwrap()
        .encode_utf16()
        .count();
    let completion = request(2, "textDocument/completion", 3, column + 4);
    let options = completion.as_array().unwrap();
    let candidate = options
        .iter()
        .find(|item| item["label"] == "Compute")
        .unwrap();
    assert_eq!(candidate["detail"], "i32 Compute(i32 left, i32 right)");
    assert_eq!(candidate["documentation"]["value"], "Inner documentation.");
    assert_eq!(candidate["labelDetails"]["detail"], "(i32 left, i32 right)");
    assert_eq!(
        candidate["textEdit"]["range"],
        json!({"start":{"line":3,"character":column},"end":{"line":3,"character":column+8}})
    );
    let signature = request(3, "textDocument/signatureHelp", 6, 26);
    assert_eq!(
        signature["signatures"][0]["label"],
        "i32 Compute(i32 left, i32 right)"
    );
    assert_eq!(signature["signatures"][0]["activeParameter"], 1);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":4,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 4);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
}

struct CompletionClient {
    process: std::process::Child,
    input: std::process::ChildStdin,
    output: BufReader<std::process::ChildStdout>,
    id: u64,
}

impl CompletionClient {
    fn start(snippets: bool) -> Self {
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
        client.request("initialize", json!({"capabilities":{"textDocument":{"completion":{"completionItem":{"snippetSupport":snippets}}}}}));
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

    fn open(&mut self, uri: &Uri, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":text}}),
        );
    }

    fn completion(&mut self, uri: &Uri, source: &str, line: usize, prefix: &str) -> Value {
        let line_text = source.lines().nth(line).unwrap();
        let end = line_text.find(prefix).unwrap() + prefix.len();
        let character = line_text[..end].encode_utf16().count();
        self.request(
            "textDocument/completion",
            json!({"textDocument":{"uri":uri},"position":{"line":line,"character":character}}),
        )
    }

    fn close(mut self) {
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        assert!(self.process.wait().unwrap().success());
    }
}

fn completion_row<'a>(items: &'a Value, label: &str) -> &'a Value {
    items
        .as_array()
        .unwrap_or_else(|| panic!("missing completion list: {items}"))
        .iter()
        .find(|item| item["label"] == label)
        .unwrap_or_else(|| panic!("{label}: {items}"))
}

#[test]
fn stdio_callable_completion_snippets_and_plain_fallback() {
    let source = concat!(
        "class Reader { public static i32 Read(i32 left, i32 right) => left + right; public static i32 Over(i32 one) => one; public static i32 Over(i32 a, i32 b) => a+b; public static i32 Optional(i32 value = 1) => value; }\n",
        "i32 Use() => Reader.Re;\n",
        "i32 Existing() => Reader.Read(3, 4);\n",
        "i32 Overloaded() => Reader.Ov;\n",
        "i32 WithDefault() => Reader.Opt;",
    );
    let uri = file_uri(std::env::temp_dir().join("member-completion-snippet.ys")).unwrap();
    for enabled in [true, false] {
        let mut client = CompletionClient::start(enabled);
        client.open(&uri, source);
        let options = client.completion(&uri, source, 1, "Reader.Re");
        let item = completion_row(&options, "Read");
        assert_eq!(
            item["textEdit"]["newText"],
            if enabled {
                "Read(${1:left}, ${2:right})$0"
            } else {
                "Read"
            }
        );
        assert_eq!(
            item["insertTextFormat"],
            if enabled { json!(2) } else { Value::Null }
        );
        let existing = client.completion(&uri, source, 2, "Reader.Re");
        assert_eq!(
            completion_row(&existing, "Read")["textEdit"]["newText"],
            "Read"
        );
        let overloaded = client.completion(&uri, source, 3, "Reader.Ov");
        let rows: Vec<_> = overloaded
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["label"] == "Over")
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row["textEdit"]["newText"] == "Over"));
        let optional = client.completion(&uri, source, 4, "Reader.Opt");
        assert_eq!(
            completion_row(&optional, "Optional")["textEdit"]["newText"],
            "Optional"
        );
        client.close();
    }
}

#[test]
fn stdio_type_auto_import_is_eager_and_rejects_duplicate_declarations() {
    let root = std::env::temp_dir().join(format!("yog-completion-import-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    std::fs::write(
        src.join("Reader.ys"),
        "namespace Storage; public class ImportProbe {}",
    )
    .unwrap();
    let uri = file_uri(src.join("Caller.ys")).unwrap();
    let source = "void Use(Imp value) { let x = move value; }";
    let mut client = CompletionClient::start(true);
    client.open(&uri, source);
    let options = client.completion(&uri, source, 0, "Imp");
    let item = completion_row(&options, "ImportProbe");
    assert_eq!(
        item["textEdit"],
        json!({"range":{"start":{"line":0,"character":9},"end":{"line":0,"character":12}},"newText":"ImportProbe"})
    );
    assert_eq!(
        item["additionalTextEdits"],
        json!([{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"newText":"using Storage;\n"}])
    );
    std::fs::write(
        src.join("Duplicate.ys"),
        "namespace Other; public class ImportProbe {}",
    )
    .unwrap();
    let ambiguous = client.completion(&uri, source, 0, "Imp");
    assert!(
        ambiguous
            .as_array()
            .is_none_or(|items| items.iter().all(|item| item["label"] != "ImportProbe"))
    );
    client.close();
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn stdio_semantic_preview_colors_new_interface_without_mutating_the_session() {
    let dir = std::env::temp_dir().join(format!("yog-semantic-preview-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("yog.toml"), "").unwrap();
    let path = dir.join("src/Reader.ys");
    let created = dir.join("src/IReader.ys");
    let source = "public class Reader { public i32 Measure(i32 value) => value; }";
    let proposed = "public class Reader : IReader { public i32 Measure(i32 value) => value; }";
    let contract = "public interface IReader {\n    i32 Measure(i32 value);\n}\n";
    std::fs::write(&path, source).unwrap();
    let uri = file_uri(&path).unwrap();
    let new_uri = file_uri(&created).unwrap();
    let root = file_uri(&dir).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":root,"capabilities":{}}})).unwrap();
    let init = reply(&mut output);
    let caps = &init["result"]["capabilities"];
    assert_eq!(caps["experimental"]["semanticTokensPreview"], true);
    let legend = caps["semanticTokensProvider"]["legend"]["tokenTypes"]
        .as_array()
        .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    let original = json!({"jsonrpc":"2.0","id":2,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}});
    write_frame(&mut input, &original).unwrap();
    let before = reply(&mut output)["result"].clone();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":3,"method":"workspace/semanticTokensPreview","params":{"documents":[{"uri":uri,"text":proposed},{"uri":new_uri,"text":contract}]}})).unwrap();
    let preview = reply(&mut output);
    assert_eq!(preview["id"], 3);
    let docs = preview["result"]["documents"].as_array().unwrap();
    let marked: SemanticTokens = serde_json::from_value(docs[1]["tokens"].clone()).unwrap();
    let marks = decode_marks(contract, &marked, legend);
    assert!(marks.contains(&(0, "IReader".into(), "type".into())));
    assert!(marks.contains(&(1, "Measure".into(), "method".into())));
    assert!(marks.contains(&(1, "value".into(), "parameter".into())));
    write_frame(&mut input, &original).unwrap();
    assert_eq!(reply(&mut output)["result"], before);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":4,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":new_uri}}})).unwrap();
    assert_eq!(reply(&mut output)["result"], Value::Null);
    assert!(!created.exists());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    let outside = file_uri(std::env::temp_dir().join("outside-preview.ys")).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":6,"method":"workspace/semanticTokensPreview","params":{"documents":[{"uri":outside,"text":contract}]}})).unwrap();
    assert_eq!(reply(&mut output)["error"]["code"], -32602);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":5,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 5);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn stdio_distinguishes_accessor_keywords_constants_and_user_identifiers() {
    let source = "public class Probe {\n public const i32 Limit = 2;\n public i32 Auto { get; private set; }\n public i32 Value { get => field; init => field = value; }\n public i32 Use(i32 field) => field + Probe.Limit;\n public async System.Threading.Tasks.Task<i32> Read() => await System.Threading.Tasks.Task.FromResult(2);\n public System.Collections.Generic.IEnumerable<i32> Items() { yield return 2; }\n public i32 Plain(i32 yield) => yield;\n}";
    let uri = file_uri(std::env::temp_dir().join("accessor-lsp.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
    let result: SemanticTokens =
        serde_json::from_value(reply(&mut output)["result"].clone()).unwrap();
    let marks = decode_marks(source, &result, legend);
    for (row, name, role) in [
        (1, "Limit", "constant"),
        (2, "get", "keyword"),
        (2, "private", "keyword"),
        (2, "set", "keyword"),
        (3, "get", "keyword"),
        (3, "init", "keyword"),
        (3, "field", "keyword"),
        (4, "field", "parameter"),
        (4, "Limit", "constant"),
        (5, "async", "keyword"),
        (5, "await", "keyword"),
        (6, "yield", "keyword"),
        (7, "yield", "parameter"),
    ] {
        assert!(
            marks.contains(&(row, name.into(), role.into())),
            "{marks:?}"
        );
    }
    assert_eq!(
        marks
            .iter()
            .filter(|(row, name, role)| *row == 3 && name == "field" && role == "keyword")
            .count(),
        2
    );
    assert!(!marks.contains(&(4, "field".into(), "keyword".into())));
    assert!(!marks.contains(&(7, "yield".into(), "keyword".into())));
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 3);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn stdio_highlights_typed_channel_binding_and_awaited_return() {
    let source = r#"using System.Threading.Channels;
using System.Threading.Tasks;
using System.Threading;
public sealed class Worker {
    public static async Task<i32> First(ChannelReader<i32> reader, Task<i32> gate, CancellationToken token) {
        await foreach (i32 item in reader.ReadAllAsync(token)) {
            return item + await gate;
        }
        return 0;
    }
    public static async Task<i32> Select(Task<bool> condition, Task<i32> first, Task<i32> second) {
        if (await condition) {
            let value = await first;
            return value;
        } else {
            let value = await second;
            return value;
        }
    }
    public static async Task<i32> Run(ChannelReader<bool> flags, Task<i32> gate) {
        let mut sum = 0;
        while (await flags.ReadAsync()) {
            let item = await gate;
            if (item == 0) continue;
            sum += item;
        }
        let item = 1;
        return sum + item;
    }
    public static async Task<i32> Stepped(ChannelReader<i32> steps, ChannelReader<bool> flags) {
        let mut count = 0;
        for (let mut i = 0; i < 10; i += await steps.ReadAsync()) {
            if (i == 0) continue;
            count += i;
        }
        do {
            count += 1;
        } while (await flags.ReadAsync());
        return count;
    }
}"#;
    let uri = file_uri(std::env::temp_dir().join("typed-channel-return.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
    let response = reply(&mut output);
    assert_eq!(response["id"], 2);
    let result: SemanticTokens = serde_json::from_value(response["result"].clone()).unwrap();
    let marks = decode_marks(source, &result, legend);
    for (row, name, role) in [
        (4, "async", "keyword"),
        (5, "await", "keyword"),
        (5, "ReadAllAsync", "method"),
        (5, "item", "variable"),
        (6, "item", "variable"),
        (6, "await", "keyword"),
        (6, "gate", "parameter"),
        (5, "token", "parameter"),
        (10, "async", "keyword"),
        (11, "await", "keyword"),
        (11, "condition", "parameter"),
        (12, "await", "keyword"),
        (12, "value", "variable"),
        (13, "value", "variable"),
        (15, "await", "keyword"),
        (15, "value", "variable"),
        (16, "value", "variable"),
        (19, "async", "keyword"),
        (21, "await", "keyword"),
        (21, "flags", "parameter"),
        (21, "ReadAsync", "method"),
        (22, "item", "variable"),
        (22, "await", "keyword"),
        (23, "item", "variable"),
        (24, "item", "variable"),
        (26, "item", "variable"),
        (27, "item", "variable"),
        (31, "i", "variable"),
        (31, "await", "keyword"),
        (31, "ReadAsync", "method"),
        (32, "i", "variable"),
        (33, "i", "variable"),
        (37, "await", "keyword"),
        (37, "ReadAsync", "method"),
    ] {
        assert!(
            marks.contains(&(row, name.into(), role.into())),
            "{marks:?}"
        );
    }
    let declaration = source.lines().nth(5).unwrap().find("item").unwrap();
    let usage = source.lines().nth(6).unwrap().find("item").unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":3,"method":"textDocument/documentHighlight","params":{"textDocument":{"uri":uri},"position":{"line":6,"character":usage}}})).unwrap();
    let highlights = reply(&mut output);
    assert_eq!(highlights["id"], 3);
    assert_eq!(
        highlights["result"],
        json!([
            {"range":{"start":{"line":5,"character":declaration},"end":{"line":5,"character":declaration+4}}},
            {"range":{"start":{"line":6,"character":usage},"end":{"line":6,"character":usage+4}}}
        ])
    );
    let branch_declaration = source.lines().nth(15).unwrap().find("value").unwrap();
    let branch_usage = source.lines().nth(16).unwrap().find("value").unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":4,"method":"textDocument/documentHighlight","params":{"textDocument":{"uri":uri},"position":{"line":16,"character":branch_usage}}})).unwrap();
    let branch_highlights = reply(&mut output);
    assert_eq!(branch_highlights["id"], 4);
    assert_eq!(
        branch_highlights["result"],
        json!([
            {"range":{"start":{"line":15,"character":branch_declaration},"end":{"line":15,"character":branch_declaration+5}}},
            {"range":{"start":{"line":16,"character":branch_usage},"end":{"line":16,"character":branch_usage+5}}}
        ])
    );
    let spans = [22, 23, 24].map(|row| {
        let column = source.lines().nth(row).unwrap().find("item").unwrap();
        json!({"range":{"start":{"line":row,"character":column},"end":{"line":row,"character":column+4}}})
    });
    let loop_usage = source.lines().nth(24).unwrap().find("item").unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":5,"method":"textDocument/documentHighlight","params":{"textDocument":{"uri":uri},"position":{"line":24,"character":loop_usage}}})).unwrap();
    let loop_highlights = reply(&mut output);
    assert_eq!(loop_highlights["id"], 5);
    assert_eq!(loop_highlights["result"], json!(spans));
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":6,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 6);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn stdio_highlights_resolved_runtime_method_groups_at_the_written_utf16_ranges() {
    let source = r#"using Yog;
public delegate i32 Reader(i32 value);
public class Probe {
    public bool Same(Shared<i32> a, Shared<i32> b) {
        string label = "🧪"; return Shared.Same(a, b);
    }
    public void Read(Reader handler) {
        Chat.Broadcast("hello");
        Player.Online();
        handler.Invoke(3);
        handler(4);
        Chat.MissingMethod();
    }
}"#;
    let uri = file_uri(std::env::temp_dir().join("not-written-method-roles.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
    let response = reply(&mut output);
    let tokens: SemanticTokens = serde_json::from_value(response["result"].clone()).unwrap();
    let marks = decode_marks(source, &tokens, legend);
    for (line, name) in [(4, "Same"), (7, "Broadcast"), (8, "Online"), (9, "Invoke")] {
        assert!(
            marks.contains(&(line, name.into(), "method".into())),
            "{name}: {marks:?}"
        );
    }
    assert!(marks.contains(&(10, "handler".into(), "parameter".into())));
    assert!(!marks.iter().any(|(_, name, _)| name == "MissingMethod"));
    // The inferred generic call has no editable source target; an exact role
    // must not fabricate a definition in the bundled library.
    let row = source.lines().nth(4).unwrap();
    let column = row[..row.find(".Same").unwrap() + 1].encode_utf16().count();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":uri},"position":{"line":4,"character":column}}})).unwrap();
    assert!(reply(&mut output)["result"].is_null());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":4,"method":"shutdown","params":null}),
    )
    .unwrap();
    reply(&mut output);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn stdio_keeps_delegate_method_group_color_when_its_shape_is_edited() {
    let source = r#"public class Reader {
    public static i32 Read(i32 value) => value;
    public void Use() {
        /* 🧪 */ Func<string, i32> callback = Reader.Read;
    }
}"#;
    let edited = source.replace("Func<string, i32>", "Func<i32, i32>");
    let uri = file_uri(std::env::temp_dir().join("delegate-shape-semantic.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    for (index, text) in [source, edited.as_str()].into_iter().enumerate() {
        if index == 1 {
            write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":text}]}})).unwrap();
        }
        let id = 2 + index * 2;
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id);
        let tokens: SemanticTokens = serde_json::from_value(response["result"].clone()).unwrap();
        let marks = decode_marks(text, &tokens, legend);
        assert!(
            marks.contains(&(3, "Read".into(), "method".into())),
            "{marks:?}"
        );
        let line = text.lines().nth(3).unwrap();
        let column = line[..line.find("Reader.Read").unwrap() + "Reader.".len()]
            .encode_utf16()
            .count();
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id+1,"method":"textDocument/definition","params":{"textDocument":{"uri":uri},"position":{"line":3,"character":column}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id + 1);
        if index == 0 {
            assert!(response["result"].is_null(), "{response}");
        } else {
            assert_eq!(response["result"]["uri"], json!(uri));
            assert_eq!(response["result"]["range"]["start"]["line"], 1);
        }
    }
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":10,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 10);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn stdio_keeps_bare_method_color_when_call_arguments_are_added() {
    let source = r#"public class Reader {
    public static i32 Read(i32 value) => value;
    public static string Read(string value) => value;
    public void Use() {
        /* 🧪 */ let result = Reader.Read;
    }
}"#;
    let edited = source.replace("Reader.Read;", "Reader.Read(3);");
    let uri = file_uri(std::env::temp_dir().join("bare-method-semantic.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    for (index, text) in [source, edited.as_str()].into_iter().enumerate() {
        if index == 1 {
            write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":text}]}})).unwrap();
        }
        let id = 2 + index * 2;
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id);
        let tokens: SemanticTokens = serde_json::from_value(response["result"].clone()).unwrap();
        let marks = decode_marks(text, &tokens, legend);
        assert!(
            marks.contains(&(4, "Read".into(), "method".into())),
            "{marks:?}"
        );
        let line = text.lines().nth(4).unwrap();
        let column = line[..line.find("Reader.Read").unwrap() + "Reader.".len()]
            .encode_utf16()
            .count();
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id+1,"method":"textDocument/definition","params":{"textDocument":{"uri":uri},"position":{"line":4,"character":column}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id + 1);
        if index == 0 {
            assert!(response["result"].is_null(), "{response}");
        } else {
            assert_eq!(response["result"]["uri"], json!(uri));
            assert_eq!(response["result"]["range"]["start"]["line"], 1);
        }
    }
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":10,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 10);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn stdio_keeps_bound_generic_method_color_when_call_arguments_are_added() {
    let source = r#"public interface Reader {
    public i32 Read(i32 value);
}
public class Probe {
    public void Use<T>(T reader) where T : Reader {
        /* 🧪 */ let result = reader.Read;
    }
}"#;
    let edited = source.replace("reader.Read;", "reader.Read(3);");
    let uri = file_uri(std::env::temp_dir().join("bound-method-semantic.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let initialized = reply(&mut output);
    let legend =
        initialized["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).unwrap();
    for (index, text) in [source, edited.as_str()].into_iter().enumerate() {
        if index == 1 {
            write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":text}]}})).unwrap();
        }
        let id = 2 + index * 2;
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id);
        let tokens: SemanticTokens = serde_json::from_value(response["result"].clone()).unwrap();
        let marks = decode_marks(text, &tokens, legend);
        assert!(
            marks.contains(&(5, "Read".into(), "method".into())),
            "{marks:?}"
        );
        let line = text.lines().nth(5).unwrap();
        let column = line[..line.find("reader.Read").unwrap() + "reader.".len()]
            .encode_utf16()
            .count();
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id+1,"method":"textDocument/definition","params":{"textDocument":{"uri":uri},"position":{"line":5,"character":column}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id + 1);
        if index == 0 {
            assert!(response["result"].is_null(), "{response}");
        } else {
            assert_eq!(response["result"]["uri"], json!(uri));
            assert_eq!(response["result"]["range"]["start"]["line"], 1);
        }
    }
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":10,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 10);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn stdio_nanites_use_only_the_exact_cached_game_index_and_refresh() {
    use std::fs;
    use yog_script_analyze::index::{Class, ClassIndex, Member, Side, access};

    let root = std::env::temp_dir().join(format!(
        "yog-editor-game-index-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let home = root.join("home");
    let index = home.join("cache/class-index/1.21.1.ydata");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(index.parent().unwrap()).unwrap();
    fs::write(
        root.join("yog.toml"),
        "[mod]\nid=\"game_probe\"\nversion=\"0.1.0\"\n",
    )
    .unwrap();
    let source = r#"targets mc 1.21.1..1.21.1;
using Player = System.Game.World.Entity.Player.Player;
void Probe(Player player) {
    /* 🧪 */ let pending = player.SetHealth;
    player.SetHealth(2.0f32);
    let health = player.Health;
    let missing = player.Missing;
}
"#;
    let uri = file_uri(root.join("src/Probe.yns")).unwrap();
    let class_index = |mc: &str, public: bool| ClassIndex {
        mc: mc.to_owned(),
        classes: vec![Class {
            name: "net/minecraft/world/entity/player/Player".into(),
            side: Side::Shared,
            access: access::PUBLIC,
            extends: None,
            implements: vec![],
            fields: vec![],
            methods: vec![
                Member {
                    name: "setHealth".into(),
                    desc: "(F)V".into(),
                    access: if public {
                        access::PUBLIC
                    } else {
                        access::PRIVATE
                    },
                },
                Member {
                    name: "getHealth".into(),
                    desc: "()F".into(),
                    access: if public {
                        access::PUBLIC
                    } else {
                        access::PRIVATE
                    },
                },
            ],
        }],
    };
    let write_index = |mc, public| {
        // Replace the versioned cache entry without an in-place partial write.
        let temp = index.with_extension("tmp");
        fs::write(&temp, yog_data::to_bytes(&class_index(mc, public))).unwrap();
        fs::rename(&temp, &index).unwrap();
    };
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .env("YOG_HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
    )
    .unwrap();
    let init = reply(&mut output);
    let legend = init["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
        .as_array()
        .unwrap();
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-nanites","version":1,"text":source}}})).unwrap();
    let mut marks = |id, source: &str| {
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id);
        let tokens: SemanticTokens = serde_json::from_value(response["result"].clone()).unwrap();
        decode_marks(source, &tokens, legend)
    };
    let method = (3, "SetHealth".into(), "method".into());
    assert!(!marks(2, source).contains(&method));
    assert!(!index.exists(), "editor created a missing class index");

    write_index("26.2", true);
    assert!(
        !marks(3, source).contains(&method),
        "wrong version was used"
    );
    write_index("1.21.1", true);
    let available = marks(4, source);
    assert!(available.contains(&method), "{available:?}");
    assert!(available.contains(&(4, "SetHealth".into(), "method".into())));
    assert!(!available.contains(&(5, "Health".into(), "method".into())));
    assert!(
        !available
            .iter()
            .any(|(line, name, _)| *line == 6 && name == "Missing")
    );

    write_index("1.21.1", false);
    assert!(!marks(5, source).contains(&method), "stale public metadata");
    fs::remove_file(&index).unwrap();
    assert!(
        !marks(6, source).contains(&method),
        "removed cache was retained"
    );
    write_index("1.21.1", true);
    assert!(marks(7, source).contains(&method));

    // Multi-target scripts must not borrow a convenient single-version index.
    let multi = source.replace("1.21.1..1.21.1", "1.21.1..26.2");
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":multi}]}})).unwrap();
    write_frame(&mut input,&json!({"jsonrpc":"2.0","id":8,"method":"textDocument/semanticTokens/full","params":{"textDocument":{"uri":uri}}})).unwrap();
    let response = reply(&mut output);
    let tokens: SemanticTokens = serde_json::from_value(response["result"].clone()).unwrap();
    assert!(!decode_marks(&multi, &tokens, legend).contains(&method));

    let column = source
        .lines()
        .nth(3)
        .unwrap()
        .split("SetHealth")
        .next()
        .unwrap()
        .encode_utf16()
        .count();
    let mut complete = |id, replacement: Option<&str>, label: &str, typed: usize| {
        if let Some(text) = replacement {
            write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":id},"contentChanges":[{"text":text}]}})).unwrap();
        }
        write_frame(&mut input, &json!({"jsonrpc":"2.0","id":id,"method":"textDocument/completion","params":{"textDocument":{"uri":uri},"position":{"line":3,"character":column+typed}}})).unwrap();
        let response = reply(&mut output);
        assert_eq!(response["id"], id);
        response["result"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["label"] == label))
            .cloned()
    };
    assert!(
        complete(10, None, "SetHealth", 4).is_none(),
        "multi-target completion guessed a version"
    );
    write_index("26.2", true);
    assert!(
        complete(11, Some(source), "SetHealth", 4).is_none(),
        "wrong version completion"
    );
    write_index("1.21.1", true);
    let candidate = complete(12, None, "SetHealth", 4).expect("exact indexed method completion");
    assert_eq!(candidate["kind"], 2);
    assert_eq!(candidate["textEdit"]["newText"], "SetHealth");
    assert_eq!(
        candidate["textEdit"]["range"],
        json!({"start":{"line":3,"character":column},"end":{"line":3,"character":column+9}})
    );
    write_index("1.21.1", false);
    assert!(
        complete(13, None, "SetHealth", 4).is_none(),
        "private method offered"
    );
    fs::remove_file(&index).unwrap();
    assert!(
        complete(14, None, "SetHealth", 4).is_none(),
        "removed cache was retained"
    );
    write_index("1.21.1", true);
    assert!(complete(15, None, "SetHealth", 4).is_some());
    let partial = source.replacen("player.SetHealth;", "player.HealthOops;", 1);
    fs::remove_file(&index).unwrap();
    assert!(complete(16, Some(&partial), "Health", 2).is_none());
    write_index("26.2", true);
    assert!(complete(17, None, "Health", 2).is_none());
    write_index("1.21.1", true);
    let property = complete(18, None, "Health", 2).expect("exact indexed getter completion");
    assert_eq!(property["kind"], 10);
    assert_eq!(property["textEdit"]["newText"], "Health");
    assert_eq!(
        property["textEdit"]["range"],
        json!({"start":{"line":3,"character":column},"end":{"line":3,"character":column+10}})
    );
    write_index("1.21.1", false);
    assert!(
        complete(19, None, "Health", 2).is_none(),
        "private getter offered"
    );
    write_index("1.21.1", true);
    let multi_property = partial.replace("1.21.1..1.21.1", "1.21.1..26.2");
    assert!(complete(20, Some(&multi_property), "Health", 2).is_none());
    assert!(complete(21, Some(&partial), "Health", 2).is_some());

    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":9,"method":"shutdown","params":null}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 9);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .unwrap();
    drop(input);
    assert!(process.wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}
