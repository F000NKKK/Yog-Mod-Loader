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
        Self::start_with_resource(false)
    }

    fn start_with_resource(create: bool) -> Self {
        let operations = if create { vec!["create"] } else { Vec::new() };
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
        let initialized = client.request(
            "initialize",
            json!({"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":true,"resourceOperations":operations}}}}),
        );
        let kinds = initialized["capabilities"]["codeActionProvider"]["codeActionKinds"]
            .as_array()
            .unwrap();
        assert!(
            kinds.contains(&json!("refactor.inline"))
                && kinds.contains(&json!("refactor.extract"))
                && kinds.contains(&json!("source.organizeImports"))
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

#[test]
fn stdio_generates_exact_missing_interface_methods_from_closed_source() {
    let root = std::env::temp_dir().join(format!("yog-interface-action-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    std::fs::write(root.join("src/Contract.ys"),"interface ActionContract { i32 Measure(i32 value); i32 Measure(string value); void Stop(); }").unwrap();
    let path = root.join("src/Impl.ys");
    let source = "class ActionImpl : ActionContract {\r\n}\r\n";
    std::fs::write(&path, source).unwrap();
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}),
    );
    let message = read_frame(&mut client.output).unwrap().unwrap();
    assert_eq!(
        message["method"], "textDocument/publishDiagnostics",
        "{message}"
    );
    let diagnostics = message["params"]["diagnostics"].clone();
    assert!(!diagnostics.as_array().unwrap().is_empty(), "{message}");
    let request = json!({"textDocument":{"uri":uri},"range":selection(source,"ActionImpl"),"context":{"diagnostics":diagnostics,"only":["quickfix"]}});
    let result = client.request("textDocument/codeAction", request.clone());
    assert_eq!(result.as_array().unwrap().len(), 1, "{result}");
    let replacement = "    public i32 Measure(i32 value) => todo!();\r\n    public i32 Measure(string value) => todo!();\r\n    public void Stop() => todo!();\r\n";
    verify(
        &result,
        &uri,
        "quickfix",
        1,
        json!({"start":{"line":1,"character":0},"end":{"line":1,"character":0}}),
        replacement,
    );
    let changed = source.replacen('}', &format!("{replacement}}}"), 1);
    client.notify(
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":changed}]}),
    );
    let message = read_frame(&mut client.output).unwrap().unwrap();
    assert_eq!(message["method"], "textDocument/publishDiagnostics");
    assert!(
        message["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["severity"] != 1),
        "{message}"
    );
    assert!(
        client
            .request("textDocument/codeAction", request)
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
    client.close();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stdio_extract_interface_keeps_closed_sibling_bindings_and_uses_buffer() {
    let root = std::env::temp_dir().join(format!("yog-extract-interface-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let path = root.join("src/Probe.ys");
    let source = "public class ExtractExample { public i32 Measure(i32 value) => value; public i32 Measure(string value) => 0; private i32 Hidden() => 5; }";
    std::fs::write(&path, "public class ExtractExample {}").unwrap();
    std::fs::write(
        root.join("src/Use.ys"),
        "i32 Use(ExtractExample example) => example.Measure(7);",
    )
    .unwrap();
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}),
    );
    let result = actions(
        &mut client,
        &uri,
        source,
        "ExtractExample",
        "refactor.extract.interface",
    );
    let action = result.as_array().unwrap();
    assert_eq!(action.len(), 1, "{result}");
    assert_eq!(action[0]["kind"], "refactor.extract.interface");
    let change = &action[0]["edit"]["documentChanges"][0];
    assert_eq!(change["textDocument"], json!({"uri":uri,"version":1}));
    let edits = change["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0]["newText"], " : IExtractExample");
    assert_eq!(
        edits[1]["newText"],
        "\n\npublic interface IExtractExample {\n    i32 Measure(i32 value);\n    i32 Measure(string value);\n}"
    );
    let mut changed = source.to_owned();
    for edit in edits.iter().rev() {
        let at = usize::try_from(edit["range"]["start"]["character"].as_u64().unwrap()).unwrap();
        changed.insert_str(at, edit["newText"].as_str().unwrap());
    }
    client.notify(
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":changed}]}),
    );
    let result = actions(
        &mut client,
        &uri,
        source,
        "ExtractExample",
        "refactor.extract.interface",
    );
    assert!(result.as_array().unwrap().is_empty(), "{result}");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "public class ExtractExample {}"
    );
    client.close();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stdio_extract_interface_file_requires_resource_capability_and_vacant_path() {
    let root =
        std::env::temp_dir().join(format!("yog-extract-interface-file-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let path = root.join("src/Probe.ys");
    let target = root.join("src/IFileProbe.ys");
    let source = "public class FileProbe { public i32 Measure(i32 value) => value; }";
    std::fs::write(&path, source).unwrap();
    std::fs::write(
        root.join("src/Use.ys"),
        "i32 Use(FileProbe item) => item.Measure(1);",
    )
    .unwrap();
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let target_uri = url::Url::from_file_path(&target).unwrap().to_string();
    let kind = "refactor.extract.interfaceFile";
    let open =
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}});
    let mut legacy = Client::start();
    legacy.notify("textDocument/didOpen", open.clone());
    assert_eq!(
        actions(&mut legacy, &uri, source, "FileProbe", kind),
        json!([])
    );
    legacy.close();
    let mut client = Client::start_with_resource(true);
    client.notify("textDocument/didOpen", open);
    let result = actions(&mut client, &uri, source, "FileProbe", kind);
    let actions_found = result.as_array().unwrap();
    assert_eq!(actions_found.len(), 1, "{result}");
    let changes = &actions_found[0]["edit"]["documentChanges"];
    assert_eq!(changes[0], json!({"kind":"create","uri":target_uri}));
    assert_eq!(
        changes[1]["textDocument"],
        json!({"uri":target_uri,"version":null})
    );
    assert_eq!(
        changes[1]["edits"][0]["newText"],
        "public interface IFileProbe {\n    i32 Measure(i32 value);\n}\n"
    );
    assert_eq!(changes[2]["textDocument"], json!({"uri":uri,"version":1}));
    assert_eq!(changes[2]["edits"][0]["newText"], " : IFileProbe");
    assert!(!target.exists());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    std::fs::write(&target, "// unrelated existing file").unwrap();
    assert_eq!(
        actions(&mut client, &uri, source, "FileProbe", kind),
        json!([])
    );
    assert_eq!(
        std::fs::read_to_string(target).unwrap(),
        "// unrelated existing file"
    );
    client.close();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stdio_moves_top_level_type_preserving_closed_references() {
    let root = std::env::temp_dir().join(format!("yog-move-type-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let path = root.join("src/Combined.ys");
    let target = root.join("src/MoveProbe.ys");
    let declaration = "public class MoveProbe { public i32 Read() => 3; }\n";
    let source = format!("{declaration}class KeepProbe {{}}\n");
    std::fs::write(&path, &source).unwrap();
    std::fs::write(
        root.join("src/Use.ys"),
        "i32 Use(MoveProbe item) => item.Read();",
    )
    .unwrap();
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let target_uri = url::Url::from_file_path(&target).unwrap().to_string();
    let mut client = Client::start_with_resource(true);
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}),
    );
    let kind = "refactor.extract.moveType";
    let result = actions(&mut client, &uri, &source, "MoveProbe", kind);
    assert_eq!(result.as_array().unwrap().len(), 1, "{result}");
    let changes = &result[0]["edit"]["documentChanges"];
    assert_eq!(changes[0], json!({"kind":"create","uri":target_uri}));
    assert_eq!(changes[1]["edits"][0]["newText"], declaration);
    assert_eq!(changes[2]["edits"][0]["newText"], "");
    assert_eq!(
        changes[2]["edits"][0]["range"],
        json!({"start":{"line":0,"character":0},"end":{"line":1,"character":0}})
    );
    assert!(!target.exists());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    std::fs::write(&target, "// keep me").unwrap();
    assert_eq!(
        actions(&mut client, &uri, &source, "MoveProbe", kind),
        json!([])
    );
    client.close();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stdio_pulls_exact_property_contract_only() {
    let root = std::env::temp_dir().join(format!("yog-pull-property-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let path = root.join("src/Contract.ys");
    let sibling = root.join("src/Second.ys");
    let source = "interface Contract {} class Reader : Contract { public i32 Count { get; set; } }";
    std::fs::write(&path, source).unwrap();
    std::fs::write(
        &sibling,
        "class Second : Contract { public i32 Count { get; set; } }",
    )
    .unwrap();
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}),
    );
    let kind = "refactor.rewrite.pullMemberUp";
    let result = actions(&mut client, &uri, source, "Count", kind);
    assert_eq!(result.as_array().unwrap().len(), 1, "{result}");
    assert_eq!(result[0]["title"], "Pull property up to Contract");
    let edit = &result[0]["edit"]["documentChanges"][0]["edits"][0];
    assert_eq!(edit["newText"], "\n    i32 Count { get; set; }\n");
    std::fs::write(
        &sibling,
        "class Second : Contract { public i64 Count { get; set; } }",
    )
    .unwrap();
    assert_eq!(actions(&mut client, &uri, source, "Count", kind), json!([]));
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
    client.close();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stdio_moves_independent_implementation_into_only_base_class() {
    let root = std::env::temp_dir().join(format!("yog-pull-base-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let path = root.join("src/Combined.ys");
    let sibling = root.join("src/Use.ys");
    let source = "public class Base {\n}\npublic class Derived : Base {\n    public i32 Read(i32 value) => value + 1;\n    public i32 Count => 3;\n    private i32 Field;\n    public i32 Dependent() => Field;\n}\n";
    std::fs::write(&path, source).unwrap();
    std::fs::write(&sibling, "i32 Use(Derived reader) => reader.Read(2);").unwrap();
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}),
    );
    let kind = "refactor.rewrite.pullMemberUp";
    let params = json!({"textDocument":{"uri":uri},"range":{"start":{"line":3,"character":15},"end":{"line":3,"character":19}},"context":{"diagnostics":[],"only":[kind]}});
    let result = client.request("textDocument/codeAction", params.clone());
    assert_eq!(result.as_array().unwrap().len(), 1, "{result}");
    assert_eq!(result[0]["title"], "Pull implementation up to Base");
    let edits = &result[0]["edit"]["documentChanges"][0]["edits"];
    assert_eq!(
        edits[0]["newText"],
        "    public i32 Read(i32 value) => value + 1;\n"
    );
    assert_eq!(edits[1]["newText"], "");
    assert_eq!(
        edits[0]["range"],
        json!({"start":{"line":1,"character":0},"end":{"line":1,"character":0}})
    );
    assert_eq!(
        edits[1]["range"],
        json!({"start":{"line":3,"character":0},"end":{"line":4,"character":0}})
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    let getter = json!({"textDocument":{"uri":uri},"range":{"start":{"line":4,"character":15},"end":{"line":4,"character":20}},"context":{"diagnostics":[],"only":[kind]}});
    let property = client.request("textDocument/codeAction", getter);
    assert_eq!(property.as_array().unwrap().len(), 1, "{property}");
    assert_eq!(
        property[0]["edit"]["documentChanges"][0]["edits"][0]["newText"],
        "    public i32 Count => 3;\n"
    );
    let dependent = json!({"textDocument":{"uri":uri},"range":{"start":{"line":6,"character":15},"end":{"line":6,"character":24}},"context":{"diagnostics":[],"only":[kind]}});
    assert_eq!(
        client.request("textDocument/codeAction", dependent),
        json!([])
    );
    std::fs::write(&sibling, "class Other : Base {}").unwrap();
    assert_eq!(client.request("textDocument/codeAction", params), json!([]));
    client.close();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stdio_organize_imports_preserves_required_using_and_comment() {
    let root = std::env::temp_dir().join(format!("yog-organize-imports-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    std::fs::write(
        src.join("Reader.ys"),
        "namespace Storage; public class Reader {}",
    )
    .unwrap();
    let uri = url::Url::from_file_path(src.join("Use.ys"))
        .unwrap()
        .to_string();
    let text = "using System; // keep\r\nusing Storage;\r\nReader Read() { return new Reader(); }";
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":4,"text":text}}),
    );
    let range = json!({"start":{"line":0,"character":0},"end":{"line":2,"character":38}});
    let request = |only: Option<&str>| {
        let context = only.map_or_else(
            || json!({"diagnostics":[]}),
            |kind| json!({"diagnostics":[],"only":[kind]}),
        );
        json!({"textDocument":{"uri":uri},"range":range,"context":context})
    };
    let actions = client.request(
        "textDocument/codeAction",
        request(Some("source.organizeImports")),
    );
    verify(
        &actions,
        &uri,
        "source.organizeImports",
        4,
        json!({"start":{"line":0,"character":0},"end":{"line":0,"character":13}}),
        "",
    );
    let ordinary = client.request("textDocument/codeAction", request(None));
    assert!(!ordinary.to_string().contains("source.organizeImports"));
    client.notify("textDocument/didChange", json!({"textDocument":{"uri":uri,"version":5},"contentChanges":[{"text":"using System; class Broken {"}]}));
    let unsafe_actions = client.request(
        "textDocument/codeAction",
        request(Some("source.organizeImports")),
    );
    assert_eq!(unsafe_actions, json!([]));
    client.close();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn stdio_cleanup_keeps_attribute_namespace_and_refuses_unknown_macro() {
    let root = std::env::temp_dir().join(format!("yog-attr-imports-{}", std::process::id()));
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    let uri = url::Url::from_file_path(src.join("FabricationFeedback.ys"))
        .unwrap()
        .to_string();
    let text = concat!(
        "using System; // keep\nusing Yog.Native;\n",
        "mod FabricationFeedback {\n",
        "    [Service(\"yog:sound/play_to_player\")]\n",
        "    static extern bool PlayToPlayer(string player, string sound, f32 volume, f32 pitch);\n",
        "    [Provide(\"yog-vlsi:fabrication_feedback\")]\n",
        "    static bool Play(string player) {\n",
        "        return PlayToPlayer(player, \"yog-vlsi:fabricate\", 1.0f32, 1.0f32);\n",
        "    }\n}",
    );
    let mut client = Client::start();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":text}}),
    );
    let request = json!({"textDocument":{"uri":uri},"range":{"start":{"line":0,"character":0},"end":{"line":9,"character":1}},"context":{"diagnostics":[],"only":["source.organizeImports"]}});
    let actions = client.request("textDocument/codeAction", request.clone());
    verify(
        &actions,
        &uri,
        "source.organizeImports",
        1,
        json!({"start":{"line":0,"character":0},"end":{"line":0,"character":13}}),
        "",
    );
    let unknown = text.replace("Provide(", "Missing(");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":unknown}]}),
    );
    assert_eq!(
        client.request("textDocument/codeAction", request.clone()),
        json!([])
    );
    std::fs::write(
        src.join("UnknownMacro.ys"),
        "[Macro] class Meta : Attribute {}\n",
    )
    .unwrap();
    client.notify(
        "textDocument/didChange",
        json!({"textDocument":{"uri":uri,"version":3},"contentChanges":[{"text":text}]}),
    );
    assert_eq!(
        client.request("textDocument/codeAction", request),
        json!([])
    );
    client.close();
    std::fs::remove_dir_all(root).unwrap();
}
