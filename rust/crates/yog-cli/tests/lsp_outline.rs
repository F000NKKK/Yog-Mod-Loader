//! Document outline is based on the open buffer, not the file on disk.

use std::{
    io::BufReader,
    process::{Command, Stdio},
};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

const SOURCE: &str = concat!(
    "namespace Example;\n/// Square.\nmacro Square { ($x:expr) => { $x * $x }; }\nenum Mode { Idle, Busy }\nclass Reader {\n    const i32 Limit = 42;\n    static i32 Read(i32 value) => Square!(value);\n}\ni32 Use() => Reader.Read(3);",
    "\ni32 Outer(i32 value) {\n",
    "    if (value > 0) {\n",
    "        i32 Twice(i32 item) {\n",
    "            i32 Add() => item + item;\n",
    "            return Add();\n",
    "        }\n",
    "        return Twice(value);\n",
    "    }\n",
    "    return value;\n",
    "}\n",
    "i32 Twice(i32 value) => value * 2;\n",
    "Func<i32> Factory() => () => {\n",
    "    i32 Compute() {\n",
    "        Func<i32> nested = () => { i32 Leaf() => 3; return Leaf(); };\n",
    "        return nested();\n",
    "    }\n",
    "    return Compute();\n",
    "};\n",
    "i32 Consumer() {\n",
    "    if (true) { Func<i32> action = () => { i32 Compute() => 4; return Compute(); }; return action(); }\n",
    "    return 0;\n",
    "}\n",
);

#[test]
fn stdio_outline_uses_nested_authored_symbols_and_refreshes() {
    let (initial, changed) = outlines(true);
    let namespace = &initial[0];
    assert_eq!(namespace["name"], "Example");
    assert_eq!(namespace["kind"], 3);
    let children = namespace["children"].as_array().unwrap();
    assert_eq!(
        children
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "Square", "Mode", "Reader", "Use", "Outer", "Twice", "Factory", "Consumer"
        ]
    );
    assert_eq!(
        children[0]["selectionRange"],
        json!({"start":{"line":2,"character":6},"end":{"line":2,"character":12}})
    );
    assert_eq!(children[1]["children"][1]["name"], "Busy");
    assert_eq!(children[1]["children"][1]["kind"], 22);
    assert_eq!(children[2]["children"][0]["kind"], 14);
    assert_eq!(children[2]["children"][1]["name"], "Read");
    assert_eq!(children[2]["children"][1]["kind"], 6);
    assert_eq!(
        children[2]["children"][1]["selectionRange"]["start"],
        json!({"line":6,"character":15})
    );
    assert_eq!(children[2]["range"]["end"], json!({"line":7,"character":1}));
    assert_eq!(changed[0]["children"][0]["name"], "Fresh");
}

#[test]
fn local_functions_belong_to_their_lexically_enclosing_functions() {
    let (initial, changed) = outlines(true);
    let outer = &initial[0]["children"][4];
    let twice = &outer["children"][0];
    assert_eq!(outer["name"], "Outer");
    assert_eq!(outer["children"].as_array().unwrap().len(), 1);
    assert_eq!(twice["name"], "Twice");
    assert_eq!(twice["kind"], 12);
    assert_eq!(twice["detail"], "i32 Twice(i32 item)");
    assert_eq!(
        twice["selectionRange"],
        json!({"start":{"line":11,"character":12},"end":{"line":11,"character":17}})
    );
    assert_eq!(twice["children"][0]["name"], "Add");
    assert_eq!(twice["children"][0]["kind"], 12);
    assert_eq!(initial[0]["children"][5]["name"], "Twice");
    assert_eq!(changed[0]["children"].as_array().unwrap().len(), 1);
}

#[test]
fn local_functions_in_lambdas_use_the_nearest_named_container() {
    let (initial, _) = outlines(true);
    let factory = &initial[0]["children"][6];
    let compute = &factory["children"][0];
    assert_eq!(factory["children"].as_array().unwrap().len(), 1);
    assert_eq!(compute["name"], "Compute");
    assert_eq!(compute["children"].as_array().unwrap().len(), 1);
    assert_eq!(compute["children"][0]["name"], "Leaf");
    let consumer = &initial[0]["children"][7];
    assert_eq!(consumer["children"].as_array().unwrap().len(), 1);
    assert_eq!(consumer["children"][0]["name"], "Compute");
    assert_ne!(
        consumer["children"][0]["selectionRange"],
        compute["selectionRange"]
    );
}

#[test]
fn clients_without_hierarchy_receive_flat_symbols() {
    let (initial, _) = outlines(false);
    let symbols = initial.as_array().unwrap();
    let read = symbols.iter().find(|s| s["name"] == "Read").unwrap();
    assert_eq!(read["containerName"], "Reader");
    for (name, container) in [
        ("Twice", "Outer"),
        ("Twice", "Example"),
        ("Add", "Twice"),
        ("Compute", "Factory"),
        ("Compute", "Consumer"),
        ("Leaf", "Compute"),
    ] {
        assert!(
            symbols
                .iter()
                .any(|entry| { entry["name"] == name && entry["containerName"] == container })
        );
    }
    assert!(read["location"]["uri"].is_string());
    assert_eq!(
        read["location"]["range"]["start"],
        json!({"line":6,"character":15})
    );
}

fn outlines(hierarchy: bool) -> (Value, Value) {
    let uri =
        url::Url::from_file_path(std::env::temp_dir().join("not-written-outline.ys")).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"textDocument":{"documentSymbol":{"hierarchicalDocumentSymbolSupport":hierarchy}}}}})).unwrap();
    assert_eq!(
        reply(&mut output)["result"]["capabilities"]["documentSymbolProvider"],
        true
    );
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri.as_str(),"languageId":"yog-script","version":1,"text":SOURCE}}})).unwrap();
    let ask = |input: &mut _, output: &mut _, id: u32| {
        write_frame(input,&json!({"jsonrpc":"2.0","id":id,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":uri.as_str()}}})).unwrap();
        let response = reply(output);
        assert_eq!(response["id"], id);
        response["result"].clone()
    };
    let initial = ask(&mut input, &mut output, 2);
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri.as_str(),"version":2},"contentChanges":[{"text":"namespace Example;\nclass Fresh {}"}]}})).unwrap();
    let changed = ask(&mut input, &mut output, 3);
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":4,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 4);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
    (initial, changed)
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

#[test]
fn workspace_symbols_include_closed_files_and_unsaved_overlays() {
    let root = std::env::temp_dir().join(format!("yog-symbols-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    std::fs::write(src.join("Closed.ys"), "class ClosedReader {}").unwrap();
    let open = src.join("Open.ys");
    std::fs::write(&open, "class StaleReader {}").unwrap();
    let uri = url::Url::from_file_path(&open).unwrap();
    let workspace_uri = url::Url::from_directory_path(&root).unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":workspace_uri.as_str(),"capabilities":{}}})).unwrap();
    assert_eq!(
        reply(&mut output)["result"]["capabilities"]["workspaceSymbolProvider"],
        true
    );
    let initial = search(&mut input, &mut output, 2, "closedreader");
    assert_eq!(initial.as_array().unwrap().len(), 1);
    assert_eq!(initial[0]["name"], "ClosedReader");
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri.as_str(),"languageId":"yog-script","version":1,"text":"class FreshReader { i32 Read() => 3; }"}}})).unwrap();
    let fresh = search(&mut input, &mut output, 3, "FreshReader.Read");
    assert_eq!(fresh.as_array().unwrap().len(), 1);
    assert_eq!(fresh[0]["name"], "Read");
    assert_eq!(fresh[0]["containerName"], "FreshReader");
    assert_eq!(fresh[0]["location"]["uri"], uri.as_str());
    assert_eq!(
        fresh[0]["location"]["range"]["start"],
        json!({"line":0,"character":24})
    );
    assert!(
        search(&mut input, &mut output, 4, "StaleReader")
            .as_array()
            .unwrap()
            .is_empty()
    );
    let closed = search(&mut input, &mut output, 5, "clsrdr");
    assert_eq!(closed[0]["name"], "ClosedReader");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":6,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 6);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
    std::fs::remove_dir_all(&root).unwrap();
}

fn search(
    input: &mut impl std::io::Write,
    output: &mut impl std::io::BufRead,
    id: u32,
    query: &str,
) -> Value {
    write_frame(
        input,
        &json!({"jsonrpc":"2.0","id":id,"method":"workspace/symbol","params":{"query":query}}),
    )
    .unwrap();
    let response = reply(output);
    assert_eq!(response["id"], id);
    response["result"].clone()
}
