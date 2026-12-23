//! Standard type-definition requests resolve a compiler-selected source type.
use std::{
    io::BufReader,
    process::{Command, Stdio},
};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};

#[test]
fn type_definition_resolves_closed_file_from_unsaved_value() {
    let root = std::env::temp_dir().join(format!("yog-type-definition-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let closed = src.join("Reader.ys");
    std::fs::write(&closed, "class Reader {}").unwrap();
    let open = url::Url::from_file_path(src.join("Use.ys")).unwrap();
    let target = url::Url::from_file_path(&closed).unwrap();
    let text = "Reader Use() { let reader = new Reader(); return reader; }";
    let at = text.rfind("reader").unwrap();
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
        reply(&mut output)["result"]["capabilities"]["typeDefinitionProvider"],
        true
    );
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":open.as_str(),"languageId":"yog-script","version":1,"text":text}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/typeDefinition","params":{"textDocument":{"uri":open.as_str()},"position":{"line":0,"character":at}}})).unwrap();
    assert_eq!(
        reply(&mut output)["result"],
        json!({"uri":target.as_str(),"range":{"start":{"line":0,"character":6},"end":{"line":0,"character":12}}})
    );
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":3,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 3);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn implementations_resolve_transitive_closed_file_from_unsaved_declaration() {
    let root = std::env::temp_dir().join(format!("yog-implementation-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let closed = src.join("Reader.ys");
    std::fs::write(&closed, "class Reader : Intermediate {}").unwrap();
    std::fs::write(
        src.join("Intermediate.ys"),
        "abstract class Intermediate : NavigationProbe {}",
    )
    .unwrap();
    let open = url::Url::from_file_path(src.join("Use.ys")).unwrap();
    let target = url::Url::from_file_path(&closed).unwrap();
    let text = "interface NavigationProbe {}";
    let at = text.find("NavigationProbe").unwrap();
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
        reply(&mut output)["result"]["capabilities"]["implementationProvider"],
        true
    );
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":open.as_str(),"languageId":"yog-script","version":1,"text":text}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/implementation","params":{"textDocument":{"uri":open.as_str()},"position":{"line":0,"character":at}}})).unwrap();
    assert_eq!(
        reply(&mut output)["result"],
        json!([{"uri":target.as_str(),"range":{"start":{"line":0,"character":6},"end":{"line":0,"character":12}}}])
    );
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":3,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 3);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn folding_uses_current_document_ranges() {
    let uri =
        url::Url::from_file_path(std::env::temp_dir().join("not-written-folding.ys")).unwrap();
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
        reply(&mut output)["result"]["capabilities"]["foldingRangeProvider"],
        true
    );
    let text = "class Probe {\n string Text = \"{{}}\";\n}";
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri.as_str(),"languageId":"yog-script","version":1,"text":text}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/foldingRange","params":{"textDocument":{"uri":uri.as_str()}}})).unwrap();
    let result = reply(&mut output)["result"].clone();
    assert_eq!(result.as_array().unwrap().len(), 1);
    assert_eq!(result[0]["startLine"], 0);
    assert_eq!(result[0]["startCharacter"], 13);
    assert_eq!(result[0]["endLine"], 2);
    assert_eq!(result[0]["endCharacter"], 0);
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri.as_str(),"version":2},"contentChanges":[{"text":"class Probe {}"}]}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":3,"method":"textDocument/foldingRange","params":{"textDocument":{"uri":uri.as_str()}}})).unwrap();
    assert_eq!(reply(&mut output)["result"], json!([]));
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":4,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 4);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
}

#[test]
fn quickfix_imports_a_unique_type_from_a_closed_file() {
    let root = std::env::temp_dir().join(format!("yog-quickfix-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    std::fs::write(
        src.join("Reader.ys"),
        "namespace Storage; public class ImportProbe {}",
    )
    .unwrap();
    let uri = url::Url::from_file_path(src.join("Use.ys")).unwrap();
    let text = "void Use(ImportProbe value) {}";
    let at = text.find("ImportProbe").unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":true}}}}})).unwrap();
    assert_eq!(
        reply(&mut output)["result"]["capabilities"]["codeActionProvider"]["codeActionKinds"],
        json!([
            "source.organizeImports",
            "quickfix",
            "refactor.extract",
            "refactor.inline",
            "refactor.extract.function",
            "refactor.extract.interface",
            "refactor.extract.interfaceFile",
            "refactor.extract.moveType",
            "refactor.rewrite.pullMemberUp"
        ])
    );
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri.as_str(),"languageId":"yog-script","version":1,"text":text}}})).unwrap();
    let notification = read_frame(&mut output).unwrap().unwrap();
    assert_eq!(notification["method"], "textDocument/publishDiagnostics");
    let range = json!({"start":{"line":0,"character":at},"end":{"line":0,"character":at+"ImportProbe".len()}});
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/codeAction","params":{"textDocument":{"uri":uri.as_str()},"range":range,"context":{"diagnostics":notification["params"]["diagnostics"],"only":["quickfix"]}}})).unwrap();
    let result = reply(&mut output)["result"].clone();
    assert_eq!(result.as_array().unwrap().len(), 1, "{notification}");
    assert_eq!(result[0]["kind"], "quickfix");
    let change = &result[0]["edit"]["documentChanges"][0];
    assert_eq!(change["textDocument"]["version"], 1);
    assert_eq!(change["edits"][0]["newText"], "using Storage;\n");
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":3,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 3);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn formatting_and_range_formatting_return_only_authored_text_edits() {
    let uri =
        url::Url::from_file_path(std::env::temp_dir().join("not-written-formatting.ys")).unwrap();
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
    let capabilities = reply(&mut output)["result"]["capabilities"].clone();
    assert_eq!(capabilities["documentFormattingProvider"], true);
    assert_eq!(capabilities["documentRangeFormattingProvider"], true);
    let text = "mod Demo {i32 X=0;}";
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri.as_str(),"languageId":"yog-script","version":1,"text":text}}})).unwrap();
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":2,"method":"textDocument/formatting","params":{"textDocument":{"uri":uri.as_str()},"options":{"tabSize":4,"insertSpaces":true}}})).unwrap();
    let result = reply(&mut output)["result"].clone();
    assert_eq!(result[0]["newText"], "mod Demo {\n    i32 X = 0;\n}");
    let changed = "mod Demo {\n i32 A=1;\n i32 B=2;\n}";
    write_frame(&mut input,&json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri.as_str(),"version":2},"contentChanges":[{"text":changed}]}})).unwrap();
    let selected = json!({"start":{"line":2,"character":1},"end":{"line":2,"character":9}});
    write_frame(&mut input, &json!({"jsonrpc":"2.0","id":3,"method":"textDocument/rangeFormatting","params":{"textDocument":{"uri":uri.as_str()},"range":selected,"options":{"tabSize":4,"insertSpaces":true}}})).unwrap();
    let result = reply(&mut output)["result"].clone();
    assert_eq!(result, json!([{"range":selected,"newText":"i32 B = 2;"}]));
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":4,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 4);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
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

fn hierarchy_call(
    input: &mut impl std::io::Write,
    output: &mut impl std::io::BufRead,
    id: u32,
    method: &str,
    params: Value,
) -> Value {
    write_frame(
        input,
        &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
    )
    .unwrap();
    let result = reply(output);
    assert_eq!(result["id"], id);
    result["result"].clone()
}

#[test]
fn type_hierarchy_uses_immediate_closed_edges_and_rejects_stale_items() {
    let root = std::env::temp_dir().join(format!("yog-type-hierarchy-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let base = src.join("Base.ys");
    let mid = src.join("Mid.ys");
    let leaf = src.join("Leaf.ys");
    std::fs::write(
        &base,
        "interface NavigationRoot<T> {}\ninterface NavigationRoot {}",
    )
    .unwrap();
    std::fs::write(&mid, "class NavigationMid : NavigationRoot<i32> {}").unwrap();
    std::fs::write(
        &leaf,
        "class NavigationLeaf : NavigationMid {}\nclass NavigationOther : NavigationRoot {}",
    )
    .unwrap();
    let open = url::Url::from_file_path(src.join("Use.ys")).unwrap();
    let base_uri = url::Url::from_file_path(&base).unwrap();
    let mid_uri = url::Url::from_file_path(&mid).unwrap();
    let text = "void Use(NavigationRoot<i32> value) {}";
    let params = json!({"textDocument":{"uri":open.as_str()},"position":{"line":0,"character":text.find("NavigationRoot").unwrap()}});
    let mut process = Command::new(env!("CARGO_BIN_EXE_yog-script-analyzer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    let initialized = hierarchy_call(
        &mut input,
        &mut output,
        1,
        "initialize",
        json!({"capabilities":{}}),
    );
    assert_eq!(initialized["capabilities"]["typeHierarchyProvider"], true);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":open.as_str(),"languageId":"yog-script","version":1,"text":text}}})).unwrap();
    let prepared = hierarchy_call(
        &mut input,
        &mut output,
        2,
        "textDocument/prepareTypeHierarchy",
        params.clone(),
    );
    assert_eq!(prepared.as_array().unwrap().len(), 1);
    let item = prepared[0].clone();
    assert_eq!(item["uri"], base_uri.as_str());
    assert_eq!(
        item["selectionRange"]["start"],
        json!({"line":0,"character":10})
    );
    assert_eq!(item["kind"], 11);
    let children = hierarchy_call(
        &mut input,
        &mut output,
        3,
        "typeHierarchy/subtypes",
        json!({"item":item}),
    );
    assert_eq!(children.as_array().unwrap().len(), 1);
    assert_eq!(children[0]["name"], "NavigationMid");
    assert_eq!(children[0]["uri"], mid_uri.as_str());
    let grandchild = hierarchy_call(
        &mut input,
        &mut output,
        4,
        "typeHierarchy/subtypes",
        json!({"item":children[0]}),
    );
    assert_eq!(grandchild.as_array().unwrap().len(), 1);
    assert_eq!(grandchild[0]["name"], "NavigationLeaf");
    let parents = hierarchy_call(
        &mut input,
        &mut output,
        5,
        "typeHierarchy/supertypes",
        json!({"item":children[0]}),
    );
    assert_eq!(parents, json!([item.clone()]));
    let mut forged = item.clone();
    forged["name"] = json!("NavigationOther");
    assert!(
        hierarchy_call(
            &mut input,
            &mut output,
            6,
            "typeHierarchy/subtypes",
            json!({"item":forged})
        )
        .is_null()
    );
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":mid_uri.as_str(),"languageId":"yog-script","version":1,"text":"class NavigationOverlay : NavigationRoot<i32> {}"}}})).unwrap();
    assert!(
        hierarchy_call(
            &mut input,
            &mut output,
            7,
            "typeHierarchy/subtypes",
            json!({"item":item})
        )
        .is_null()
    );
    let fresh = hierarchy_call(
        &mut input,
        &mut output,
        8,
        "textDocument/prepareTypeHierarchy",
        params,
    );
    let current = hierarchy_call(
        &mut input,
        &mut output,
        9,
        "typeHierarchy/subtypes",
        json!({"item":fresh[0]}),
    );
    assert_eq!(current.as_array().unwrap().len(), 1);
    assert_eq!(current[0]["name"], "NavigationOverlay");
    std::fs::write(&leaf, "class NavigationNewLeaf : NavigationOverlay {}").unwrap();
    assert!(
        hierarchy_call(
            &mut input,
            &mut output,
            10,
            "typeHierarchy/subtypes",
            json!({"item":current[0]})
        )
        .is_null()
    );
    write_frame(
        &mut input,
        &json!({"jsonrpc":"2.0","id":11,"method":"shutdown"}),
    )
    .unwrap();
    assert_eq!(reply(&mut output)["id"], 11);
    write_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
    assert!(process.wait().unwrap().success());
    std::fs::remove_dir_all(&root).unwrap();
}
