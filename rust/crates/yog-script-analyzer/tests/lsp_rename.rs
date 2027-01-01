//! F2 refactoring through the real stdio server takes only resolved edits.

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
    type_parameter_kind: usize,
}

impl Client {
    fn new(versioned: bool, text: &str) -> Self {
        Self::at_path(
            versioned,
            text,
            &std::env::temp_dir().join("not-written-rename.ys"),
        )
    }

    fn at_path(versioned: bool, text: &str, path: &std::path::Path) -> Self {
        let uri = url::Url::from_file_path(path).unwrap().to_string();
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
            uri,
            id: 0,
            type_parameter_kind: 0,
        };
        let response = client.request(
            "initialize",
            json!({"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":versioned}}}}),
        );
        assert_eq!(
            response["result"]["capabilities"]["renameProvider"]["prepareProvider"],
            true
        );
        client.type_parameter_kind =
            response["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
                .as_array()
                .unwrap()
                .iter()
                .position(|kind| kind == "typeParameter")
                .unwrap();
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

struct Project(std::path::PathBuf);

impl Project {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("yog-rename-{label}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("src")).unwrap();
        std::fs::write(path.join("yog.toml"), "").unwrap();
        Self(path)
    }
    fn write(&self, name: &str, text: &str) -> std::path::PathBuf {
        let path = self.0.join("src").join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn project_rename_preserves_overloads_and_closed_file_versions() {
    let project = Project::new("overload");
    let library = project.write("Reader.ys", "namespace Example; public class Reader { public static i32 Read(i32 value) => value; public static i32 Read(i32 a, i32 b) => a+b; public static i32 Other(i32 value) => value; }");
    let source = "using Example; i32 Use() => Reader.Read(3);";
    let caller = project.write(
        "Caller.ys",
        "using Example; i32 Use() => Reader.Read(3, 4);",
    );
    let disk = project.write(
        "Disk.ys",
        "using Example; i32 Disk() => Reader.Read(7); i32 Pair() => Reader.Read(3, 4);",
    );
    let mut client = Client::at_path(true, source, &caller);
    let pos = u32::try_from(source.find("Read(").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, pos));
    assert_eq!(prepare["result"]["placeholder"], "Read", "{prepare}");
    let rejected = client.rename(0, pos, "Other");
    assert_eq!(rejected["error"]["code"], -32803);
    let response = client.rename(0, pos, "Measure");
    let changes = response["result"]["documentChanges"]
        .as_array()
        .expect("project workspace edit");
    assert_eq!(changes.len(), 3, "{response}");
    for change in changes {
        let uri = change["textDocument"]["uri"].as_str().unwrap();
        let edits = change["edits"].as_array().unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0]["newText"], "Measure");
        assert_eq!(
            change["textDocument"]["version"],
            if uri == client.uri {
                json!(1)
            } else {
                Value::Null
            }
        );
    }
    assert!(std::fs::read_to_string(library).unwrap().contains("Read("));
    assert!(
        std::fs::read_to_string(disk)
            .unwrap()
            .contains("Reader.Read(7)")
    );
    client.close();
}

fn caller_source(i: usize, calls: usize) -> String {
    format!(
        "using Example; i32 Use{i}() => {};",
        vec!["Reader.Read(1)"; calls].join(" + ")
    )
}

#[test]
fn project_rename_handles_two_hundred_references_across_thirty_files() {
    let project = Project::new("scale");
    project.write(
        "Reader.ys",
        "namespace Example; public class Reader { public static i32 Read(i32 value) => value; }",
    );
    for i in 0..29 {
        project.write(
            &format!("Caller{i:02}.ys"),
            &caller_source(i, if i == 28 { 4 } else { 7 }),
        );
    }
    let source = caller_source(0, 7);
    let caller = project.0.join("src/Caller00.ys");
    let mut client = Client::at_path(true, &source, &caller);
    let pos = u32::try_from(source.find("Read(").unwrap()).unwrap();
    let response = client.rename(0, pos, "Measure");
    let changes = response["result"]["documentChanges"]
        .as_array()
        .expect("project workspace edit");
    assert_eq!(changes.len(), 30);
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        201
    );
    assert!(
        changes
            .iter()
            .flat_map(|change| change["edits"].as_array().unwrap())
            .all(|edit| edit["newText"] == "Measure")
    );
    apply_test_edits(&mut client, changes);
    let params = json!({"textDocument":{"uri":client.uri},"position":{"line":0,"character":pos},"context":{"includeDeclaration":true}});
    let references = client.request("textDocument/references", params);
    assert_eq!(references["result"].as_array().unwrap().len(), 201);
    client.close();
}

fn apply_test_edits(client: &mut Client, changes: &[Value]) {
    // All scale fixtures are single-line ASCII. Apply exactly the ranges
    // produced on the wire, leaving the active editor unsaved.
    for change in changes {
        let uri = change["textDocument"]["uri"].as_str().unwrap();
        let path = url::Url::parse(uri).unwrap().to_file_path().unwrap();
        let mut text = std::fs::read_to_string(&path).unwrap();
        for edit in change["edits"].as_array().unwrap().iter().rev() {
            let start = &edit["range"]["start"];
            let end = &edit["range"]["end"];
            assert_eq!(start["line"], 0);
            assert_eq!(end["line"], 0);
            let from = usize::try_from(start["character"].as_u64().unwrap()).unwrap();
            let to = usize::try_from(end["character"].as_u64().unwrap()).unwrap();
            assert_eq!(&text[from..to], "Read");
            text.replace_range(from..to, edit["newText"].as_str().unwrap());
        }
        if uri == client.uri {
            client.notify(
                "textDocument/didChange",
                json!({"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":text}]}),
            );
        } else {
            std::fs::write(path, text).unwrap();
        }
    }
}

#[test]
fn generated_reference_prevents_a_partial_project_edit() {
    let project = Project::new("generated");
    let source =
        "namespace Example; public class Reader { public static i32 Read(i32 value) => value; }";
    let library = project.write("Reader.ys", source);
    let generated = project.0.join(yog_ids::project::GENERATED);
    std::fs::create_dir_all(&generated).unwrap();
    std::fs::write(
        generated.join("Generated.ys"),
        "using Example; i32 Generated() => Reader.Read(3);",
    )
    .unwrap();
    let mut client = Client::at_path(true, source, &library);
    let pos = u32::try_from(source.find("Read(").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, pos));
    assert!(prepare["result"].is_null(), "{prepare}");
    let response = client.rename(0, pos, "Measure");
    assert_eq!(response["error"]["code"], -32803);
    assert!(response.get("result").is_none());
    client.close();
}

#[test]
fn project_parameter_rename_updates_named_call_labels_and_the_method_body() {
    let project = Project::new("named");
    let source = "using Example; i32 Use() => Reader.Read(value: 3);";
    let declaration = "namespace Example; public class Reader { public static i32 Read(i32 value) => value; public static i32 Read(i32 value, i32 other) => value+other; }";
    project.write("Reader.ys", declaration);
    let caller = project.write("Caller.ys", source);
    project.write(
        "Other.ys",
        "using Example; i32 Other() => Reader.Read(value: 1, other: 2);",
    );
    let mut client = Client::at_path(true, source, &caller);
    let cursor = u32::try_from(source.find("value:").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "value", "{prepare}");
    let references = client.request("textDocument/references", json!({"textDocument":{"uri":client.uri},"position":{"line":0,"character":cursor},"context":{"includeDeclaration":true}}));
    assert_eq!(references["result"].as_array().unwrap().len(), 3);
    let response = client.rename(0, cursor, "amount");
    let changes = response["result"]["documentChanges"]
        .as_array()
        .expect("named parameter workspace edit");
    assert_eq!(changes.len(), 2, "{response}");
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        3
    );
    assert!(changes.iter().all(|change| {
        !change["textDocument"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("/Other.ys")
    }));
    client.close();
}

#[test]
fn prepare_checks_unsaved_siblings_before_offering_project_rename() {
    let project = Project::new("broken-sibling");
    let source =
        "namespace Example; public class Reader { public static i32 Read(i32 value) => value; }";
    let library = project.write("Reader.ys", source);
    let sibling = project.write(
        "Sibling.ys",
        "using Example; i32 Use() => Reader.Read(value: 3);",
    );
    let mut client = Client::at_path(true, source, &library);
    let cursor = u32::try_from(source.find("value").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "value", "{prepare}");
    let sibling_uri = url::Url::from_file_path(sibling).unwrap().to_string();
    client.notify("textDocument/didOpen", json!({
        "textDocument":{"uri":sibling_uri,"languageId":"yog-script","version":1,"text":"using Example; i32 Use() => Reader.Read(value: \"bad\");"}
    }));
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert!(prepare["result"].is_null(), "{prepare}");
    let rejected = client.rename(0, cursor, "amount");
    assert_eq!(rejected["error"]["code"], -32803);
    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument":{"uri":sibling_uri,"version":2},
            "contentChanges":[{"text":"using Example; i32 Use() => Reader.Read(value: 4);"}]
        }),
    );
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "value", "{prepare}");
    let result = client.rename(0, cursor, "amount");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .expect("checked parameter edit");
    assert_eq!(changes.len(), 2, "{result}");
    assert!(
        changes
            .iter()
            .any(|change| change["textDocument"] == json!({"uri":sibling_uri,"version":2}))
    );
    client.close();
}

#[test]
fn sealed_class_instance_renames_preserve_overloads_and_named_parameters() {
    let project = Project::new("instance");
    let declaration = "namespace Example; public sealed class Reader { public i32 Read(i32 value) => value; public i32 Read(i32 value, i32 other) => value+other; }";
    project.write("Reader.ys", declaration);
    let source = "using Example; i32 Use(Reader reader) => reader.Read(value: 3);";
    let caller = project.write("Caller.ys", source);
    project.write(
        "Other.ys",
        "using Example; i32 Other(Reader reader) => reader.Read(value: 1, other: 2);",
    );
    let mut client = Client::at_path(true, source, &caller);
    for (old, new, count) in [("Read(", "Measure", 2), ("value:", "amount", 3)] {
        let cursor = u32::try_from(source.find(old).unwrap()).unwrap();
        let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
        assert_eq!(
            prepare["result"]["placeholder"],
            old.trim_end_matches(['(', ':']),
            "{prepare}"
        );
        let result = client.rename(0, cursor, new);
        let changes = result["result"]["documentChanges"]
            .as_array()
            .expect("checked instance edit");
        assert_eq!(changes.len(), 2, "{result}");
        assert_eq!(
            changes
                .iter()
                .map(|change| change["edits"].as_array().unwrap().len())
                .sum::<usize>(),
            count
        );
        assert!(changes.iter().all(|change| {
            !change["textDocument"]["uri"]
                .as_str()
                .unwrap()
                .ends_with("/Other.ys")
        }));
    }
    client.close();
}

#[test]
fn instance_rename_follows_interface_dispatch() {
    let project = Project::new("interface");
    let declaration = "namespace Example; public interface IReader { i32 Read(i32 value); } public sealed class Reader : IReader { public i32 Read(i32 value) => value; }";
    let library = project.write("Reader.ys", declaration);
    let source = declaration;
    let mut client = Client::at_path(true, source, &library);
    let cursor = u32::try_from(source.rfind("Read(").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "Read", "{prepare}");
    let result = client.rename(0, cursor, "Measure");
    let edits = result["result"]["documentChanges"][0]["edits"]
        .as_array()
        .unwrap_or_else(|| panic!("{result}"));
    assert_eq!(edits.len(), 2);
    assert!(edits.iter().all(|edit| edit["newText"] == "Measure"));
    client.close();
}

#[test]
fn private_instance_rename_ignores_public_methods_and_rejects_collisions() {
    let project = Project::new("private");
    let source = "public class Reader { private i32 Read(i32 value) => value; public i32 Other(i32 value) => value; public i32 Use() => Read(value: 3); }";
    let library = project.write("Reader.ys", source);
    project.write("Different.ys", "public class Different { public i32 Read(i32 value) => value; public i32 Use() => Read(value: 4); }");
    let mut client = Client::at_path(true, source, &library);
    let cursor = u32::try_from(source.rfind("Read(").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "Read", "{prepare}");
    let rejected = client.rename(0, cursor, "Other");
    assert_eq!(rejected["error"]["code"], -32803);
    let result = client.rename(0, cursor, "Measure");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .expect("private method edit");
    assert_eq!(changes.len(), 1, "{result}");
    assert_eq!(changes[0]["edits"].as_array().unwrap().len(), 2);
    let position = u32::try_from(source.rfind("value:").unwrap()).unwrap();
    let result = client.rename(0, position, "amount");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .expect("private parameter edit");
    assert_eq!(changes.len(), 1, "{result}");
    assert_eq!(changes[0]["edits"].as_array().unwrap().len(), 3);
    let public = u32::try_from(source.find("Other(").unwrap()).unwrap();
    assert!(client.request("textDocument/prepareRename", client.at(0, public))["result"].is_null());
    client.close();
}

#[test]
fn field_rename_includes_object_initializer_and_qualified_reads() {
    let project = Project::new("field");
    let source = "namespace Example; public sealed class Reader { public i32 Count; public i32 Read(i32 Count) => this.Count + Count; }";
    project.write("Reader.ys", source);
    let usage = "using Example; Reader Make() => new Reader { Count = 3 }; i32 Use(Reader reader) => reader.Count; bool Has(Reader reader) => reader is Reader { Count: 3 };";
    let caller = project.write("Caller.ys", usage);
    project.write(
        "Other.ys",
        "public sealed class Other { public i32 Count; public i32 Read() => this.Count; }",
    );
    let mut client = Client::at_path(true, usage, &caller);
    for marker in ["Count =", "Count;", "Count:"] {
        let cursor = u32::try_from(usage.find(marker).unwrap()).unwrap();
        let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
        assert_eq!(prepare["result"]["placeholder"], "Count", "{prepare}");
        let result = client.rename(0, cursor, "Amount");
        let changes = result["result"]["documentChanges"]
            .as_array()
            .expect("checked field edit");
        assert_eq!(changes.len(), 2, "{result}");
        assert_eq!(
            changes
                .iter()
                .map(|change| change["edits"].as_array().unwrap().len())
                .sum::<usize>(),
            5
        );
        assert!(changes.iter().all(|change| {
            !change["textDocument"]["uri"]
                .as_str()
                .unwrap()
                .ends_with("/Other.ys")
        }));
    }
    client.close();
}

#[test]
fn property_rename_handles_get_set_init_without_touching_backing_fields() {
    let project = Project::new("property");
    let source = "namespace Example; public sealed class Reader { private i32 storage; public i32 Count { get { return storage; } set { storage = value; } } public required i32 Limit { get; init; } }";
    project.write("Reader.ys", source);
    let usage = "using Example; Reader Make() => new Reader { Count = 3, Limit = 5 }; i32 Use(Reader reader) { reader.Count = 4; return reader.Count + reader.Limit; }";
    let caller = project.write("Caller.ys", usage);
    project.write("Other.ys", "public sealed class Other { public i32 Count { get; set; } public i32 Limit { get; init; } }");
    let mut client = Client::at_path(true, usage, &caller);
    for (marker, old, new, total) in [
        ("Count =", "Count", "Amount", 4),
        ("Limit =", "Limit", "Maximum", 3),
    ] {
        let cursor = u32::try_from(usage.find(marker).unwrap()).unwrap();
        let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
        assert_eq!(prepare["result"]["placeholder"], old, "{prepare}");
        let result = client.rename(0, cursor, new);
        let changes = result["result"]["documentChanges"]
            .as_array()
            .expect("checked property edit");
        assert_eq!(changes.len(), 2, "{result}");
        assert_eq!(
            changes
                .iter()
                .map(|change| change["edits"].as_array().unwrap().len())
                .sum::<usize>(),
            total
        );
        assert!(changes.iter().all(|change| {
            !change["textDocument"]["uri"]
                .as_str()
                .unwrap()
                .ends_with("/Other.ys")
        }));
    }
    client.close();
}

#[test]
fn property_rename_refuses_interface_implementations() {
    let project = Project::new("property-interface");
    let source = "public interface IReader { i32 Count { get; set; } } public sealed class Reader : IReader { public i32 Count { get; set; } }";
    let library = project.write("Reader.ys", source);
    let mut client = Client::at_path(true, source, &library);
    let cursor = u32::try_from(source.rfind("Count").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert!(prepare["result"].is_null(), "{prepare}");
    let result = client.rename(0, cursor, "Amount");
    assert_eq!(result["error"]["code"], -32803);
    client.close();
}

#[test]
fn enum_variant_rename_includes_qualified_and_shorthand_patterns() {
    let project = Project::new("variants");
    project.write(
        "Mode.ys",
        "namespace Example; public enum Mode { Idle, Charging(i32 Rate) }",
    );
    let usage = "using Example; Mode Make() => Mode.Charging(2); Mode Rest() => Mode.Idle; i32 Read(Mode mode) => mode switch { Mode.Charging(let r) => r, Idle => 0 }; bool IsIdle(Mode mode) => mode is Mode.Idle;";
    let caller = project.write("Caller.ys", usage);
    project.write(
        "Other.ys",
        "public enum Other { Idle, Charging(i32 Rate) } Other MakeOther() => Other.Idle;",
    );
    let mut client = Client::at_path(true, usage, &caller);
    for (marker, old, new, total) in [
        ("Charging(2)", "Charging", "Active", 3),
        ("Mode.Idle;", "Idle", "Resting", 4),
    ] {
        let cursor = u32::try_from(
            usage.find(marker).unwrap() + if marker.starts_with("Mode.") { 5 } else { 0 },
        )
        .unwrap();
        let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
        assert_eq!(prepare["result"]["placeholder"], old, "{prepare}");
        let result = client.rename(0, cursor, new);
        let changes = result["result"]["documentChanges"]
            .as_array()
            .expect("checked enum edit");
        assert_eq!(changes.len(), 2, "{result}");
        assert_eq!(
            changes
                .iter()
                .map(|change| change["edits"].as_array().unwrap().len())
                .sum::<usize>(),
            total
        );
        assert!(changes.iter().all(|change| {
            !change["textDocument"]["uri"]
                .as_str()
                .unwrap()
                .ends_with("/Other.ys")
        }));
    }
    client.close();
}

#[test]
fn enum_variant_rename_refuses_unresolved_pattern_occurrences() {
    let project = Project::new("unresolved-variant");
    let source = "public enum Mode { Idle, Full }";
    let library = project.write("Mode.ys", source);
    project.write(
        "Dynamic.ys",
        "bool IsIdle(object value) => value is Mode.Idle;",
    );
    let mut client = Client::at_path(true, source, &library);
    let cursor = u32::try_from(source.find("Idle").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert!(prepare["result"].is_null(), "{prepare}");
    let result = client.rename(0, cursor, "Resting");
    assert_eq!(result["error"]["code"], -32803);
    project.write(
        "Dynamic.ys",
        "bool IsIdle(object value) => value is Mode.Resting;",
    );
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "Idle", "{prepare}");
    let result = client.rename(0, cursor, "Resting");
    assert_eq!(result["error"]["code"], -32803);
    let result = client.rename(0, cursor, "Quiet");
    assert_eq!(
        result["result"]["documentChanges"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    client.close();
}

#[test]
fn class_rename_includes_explicit_constructor_and_written_types() {
    let project = Project::new("class-name");
    let source = "namespace Example; public class Reader { public Reader(i32 value) {} public static i32 Read() => 3; }";
    project.write("Reader.ys", source);
    let usage = "using Example; Reader Make() => new Reader(1); i32 Use(Reader reader) => Reader.Read(); bool Matches(object value) => value is Reader;";
    let caller = project.write("Caller.ys", usage);
    project.write("Other.ys", "namespace Example; public class Sensor {}");
    let mut client = Client::at_path(true, usage, &caller);
    let cursor = u32::try_from(usage.find("Reader(1)").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "Reader", "{prepare}");
    let rejected = client.rename(0, cursor, "Sensor");
    assert_eq!(rejected["error"]["code"], -32803);
    let result = client.rename(0, cursor, "Monitor");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .expect("checked type edit");
    assert_eq!(changes.len(), 2, "{result}");
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        7
    );
    client.close();
}

#[test]
fn enum_type_rename_includes_pattern_qualifiers() {
    let project = Project::new("enum-name");
    project.write(
        "Mode.ys",
        "namespace Example; public enum Mode { Idle, Charging(i32 Rate) }",
    );
    let usage = "using Example; Mode Make() => Mode.Charging(2); i32 Read(Mode mode) => mode switch { Mode.Charging(let r) => r, Mode.Idle => 0 };";
    let caller = project.write("Caller.ys", usage);
    let mut client = Client::at_path(true, usage, &caller);
    let cursor = u32::try_from(usage.find("Mode.Charging").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "Mode", "{prepare}");
    let result = client.rename(0, cursor, "OperationMode");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("checked enum type edit: {result}"));
    assert_eq!(changes.len(), 2, "{result}");
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        6
    );
    client.close();
}

#[test]
fn struct_rename_preserves_written_and_constructor_types() {
    let project = Project::new("struct-name");
    project.write(
        "Sample.ys",
        "namespace Example; public struct Sample { public i32 Count; }",
    );
    let usage = "using Example; Sample Make() => new Sample { Count = 2 }; i32 Read(Sample value) => value.Count;";
    let caller = project.write("Caller.ys", usage);
    let mut client = Client::at_path(true, usage, &caller);
    let cursor = u32::try_from(usage.find("Sample {").unwrap()).unwrap();
    let result = client.rename(0, cursor, "Measurement");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("checked struct type edit: {result}"));
    assert_eq!(changes.len(), 2);
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        4
    );
    client.close();
}

#[test]
fn generic_type_rename_keeps_other_arities_and_updates_constructor_names() {
    let project = Project::new("generic-type");
    project.write(
        "Plain.ys",
        "namespace Example; public class Selector { public static i32 Read() => 0; }",
    );
    project.write("Generic.ys", "namespace Example; public class Selector<T> { public Selector(T value) {} public static i32 Read() => 1; }");
    project.write(
        "Pair.ys",
        "namespace Example; public class Selector<T,U> { public static i32 Read() => 2; }",
    );
    let usage = "using Example; Selector<i32> Make() => new Selector<i32>(3); i32 Plain() => Selector.Read(); i32 Generic() => Selector<i32>.Read(); i32 Pair() => Selector<i32,string>.Read();";
    let caller = project.write("Caller.ys", usage);
    project.write(
        "Conflict.ys",
        "namespace Example; public class Occupied<T> {}",
    );
    let mut client = Client::at_path(true, usage, &caller);
    let cursor = u32::try_from(usage.find("Selector<i32>.Read").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "Selector", "{prepare}");
    let rejected = client.rename(0, cursor, "Occupied");
    assert_eq!(rejected["error"]["code"], -32803);
    let result = client.rename(0, cursor, "GenericSelector");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("checked generic type edit: {result}"));
    assert_eq!(changes.len(), 2, "{result}");
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        5
    );
    assert!(changes.iter().all(|change| {
        let uri = change["textDocument"]["uri"].as_str().unwrap();
        !uri.ends_with("/Plain.ys") && !uri.ends_with("/Pair.ys")
    }));
    client.close();
}

#[test]
fn generic_struct_rename_keeps_nested_arguments_intact() {
    let project = Project::new("generic-struct");
    project.write(
        "Slot.ys",
        "namespace Example; public struct Slot<T> { public T Value; }",
    );
    let usage = "using Example; Slot<Slot<i32>> Read(Slot<Slot<i32>> value) => value;";
    let caller = project.write("Caller.ys", usage);
    let mut client = Client::at_path(true, usage, &caller);
    let cursor = u32::try_from(usage.find("Slot<Slot").unwrap()).unwrap();
    // A library homonym in a different namespace no longer merges its
    // members into the authored type. Renaming is legal when no existing
    // references to that library name would be captured.
    let homonym = client.rename(0, cursor, "Cell");
    let changes = homonym["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("checked library homonym edit: {homonym}"));
    assert_eq!(changes.len(), 2);
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        5
    );
    let result = client.rename(0, cursor, "MeasurementSlot");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("checked generic struct edit: {result}"));
    assert_eq!(changes.len(), 2);
    assert_eq!(
        changes
            .iter()
            .map(|change| change["edits"].as_array().unwrap().len())
            .sum::<usize>(),
        5
    );
    client.close();
}

#[test]
fn generic_struct_rename_rejects_existing_library_reference_and_same_namespace_collision() {
    let project = Project::new("generic-struct-conflicts");
    project.write(
        "Slot.ys",
        "namespace Example; public struct Slot<T> { public T Value; }",
    );
    project.write(
        "Occupied.ys",
        "namespace Example; public struct Occupied<T> { public T Value; }",
    );
    project.write(
        "LibraryUse.ys",
        "using System; Cell<i32> Existing() => new Cell<i32>(9);",
    );
    let usage = "using Example; Slot<Slot<i32>> Read(Slot<Slot<i32>> value) => value;";
    let caller = project.write("Caller.ys", usage);
    let mut client = Client::at_path(true, usage, &caller);
    let cursor = u32::try_from(usage.find("Slot<Slot").unwrap()).unwrap();
    for name in ["Occupied", "Cell"] {
        let rejected = client.rename(0, cursor, name);
        assert_eq!(rejected["error"]["code"], -32803, "{name}: {rejected}");
        assert!(rejected.get("result").is_none());
    }
    client.close();
}

#[test]
fn macro_rename_updates_rule_calls_and_invocations_without_touching_strings() {
    let source = "macro Square { ($x:expr) => { $x * $x }; }\nmacro Wrap { ($x:expr) => { Square!($x) }; }\ni32 A() => Square!(3);\ni32 B() => Wrap!(Square!(2));\nstring Literal() => \"Square!(3)\"; // Square!(3)";
    let project = Project::new("macro");
    let path = project.write("Main.ys", source);
    project.write(
        "Sibling.ys",
        "macro Square { ($x:expr) => { $x }; } i32 Other() => Square!(1);",
    );
    let mut client = Client::at_path(true, source, &path);
    let prepare = client.request("textDocument/prepareRename", client.at(2, 11));
    assert_eq!(prepare["result"]["placeholder"], "Square", "{prepare}");
    for forbidden in ["Wrap", "dbg"] {
        let rejected = client.rename(2, 11, forbidden);
        assert_eq!(rejected["error"]["code"], -32803);
    }
    let result = client.rename(2, 11, "Product");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("macro edit: {result}"));
    assert_eq!(changes.len(), 1);
    let edits = changes[0]["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 4);
    assert!(
        edits
            .iter()
            .all(|edit| edit["range"]["start"]["line"].as_u64().unwrap() < 4)
    );
    client.close();
}

#[test]
fn type_parameter_rename_includes_constraints_and_keeps_other_scopes() {
    let source = "public class Box<T,TOther> where T : class { public T Read(T value) => value; }\nT Identity<T>(T value) where T : struct => value;";
    let mut client = Client::new(true, source);
    let cursor = u32::try_from(source.find("T,TOther").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "T", "{prepare}");
    let tokens = client.request(
        "textDocument/semanticTokens/full",
        json!({"textDocument":{"uri":client.uri}}),
    );
    let tokens = tokens["result"]["data"].as_array().unwrap();
    assert_eq!(
        tokens
            .as_chunks::<5>()
            .0
            .iter()
            .filter(|token| token[3] == json!(client.type_parameter_kind))
            .count(),
        9
    );
    let references = client.request("textDocument/references", json!({"textDocument":{"uri":client.uri},"position":{"line":0,"character":cursor},"context":{"includeDeclaration":true}}));
    assert_eq!(references["result"].as_array().unwrap().len(), 4);
    let rejected = client.rename(0, cursor, "TOther");
    assert_eq!(rejected["error"]["code"], -32803);
    let result = client.rename(0, cursor, "TItem");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("type parameter edit: {result}"));
    assert_eq!(changes.len(), 1);
    let edits = changes[0]["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 4);
    assert!(edits.iter().all(|edit| edit["range"]["start"]["line"] == 0));
    client.close();
}

#[test]
fn lifetime_rename_keeps_other_scopes_and_character_literals() {
    let source = "public static class Borrows { public static in 'a i32 First<'a>(in 'a List<i32> items) => items[0]; public static in 'a i32 Second<'a>(in 'a List<i32> items) => items[1]; public static char Letter() => 'a'; }";
    let mut client = Client::new(true, source);
    let cursor = u32::try_from(source.find("'a i32 First").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepare["result"]["placeholder"], "'a", "{prepare}");
    let references = client.request("textDocument/references", json!({"textDocument":{"uri":client.uri},"position":{"line":0,"character":cursor},"context":{"includeDeclaration":true}}));
    assert_eq!(references["result"].as_array().unwrap().len(), 3);
    for forbidden in ["data", "'static", "'a'", "'_"] {
        let result = client.rename(0, cursor, forbidden);
        assert_eq!(result["error"]["code"], -32803);
    }
    let result = client.rename(0, cursor, "'data");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("lifetime edit: {result}"));
    assert_eq!(changes.len(), 1);
    let edits = changes[0]["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 3);
    assert!(
        edits
            .iter()
            .all(|edit| edit["range"]["start"]["character"].as_u64().unwrap()
                < source.find("Second").unwrap() as u64
                && edit["newText"] == "'data")
    );
    client.close();
}

#[test]
fn label_rename_preserves_value_namespace_and_other_callables() {
    let source = "void First(i32 n) { let target = 1; goto target; target: if (n > target) { goto target; } }\nvoid Second() { target: goto target; }";
    let mut client = Client::new(true, source);
    let cursor = u32::try_from(source.find("goto target").unwrap() + 5).unwrap();
    let prepared = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepared["result"]["placeholder"], "target", "{prepared}");
    let definition = client.request("textDocument/definition", client.at(0, cursor));
    assert_eq!(
        definition["result"]["range"]["start"]["character"],
        source.find("target:").unwrap()
    );
    let refs = client.request("textDocument/references", json!({"textDocument":{"uri":client.uri},"position":{"line":0,"character":cursor},"context":{"includeDeclaration":true}}));
    assert_eq!(refs["result"].as_array().unwrap().len(), 3);
    let renamed = client.rename(0, cursor, "finish");
    let edits = renamed["result"]["documentChanges"][0]["edits"]
        .as_array()
        .unwrap_or_else(|| panic!("{renamed}"));
    assert_eq!(edits.len(), 3);
    assert!(
        edits
            .iter()
            .all(|edit| edit["range"]["start"]["line"] == 0 && edit["newText"] == "finish")
    );
    client.close();
}

#[test]
fn local_function_rename_includes_recursion_and_method_group() {
    let source = "i32 Run() { Func<i32,i32> callback = Fact; return callback(4) + Fact(3); i32 Fact(i32 k) => k <= 1 ? 1 : k * Fact(k - 1); }\ni32 Fact(i32 k) => k;";
    let mut client = Client::new(true, source);
    let cursor = u32::try_from(source.find("Fact;").unwrap()).unwrap();
    let prepared = client.request("textDocument/prepareRename", client.at(0, cursor));
    assert_eq!(prepared["result"]["placeholder"], "Fact", "{prepared}");
    let definition = client.request("textDocument/definition", client.at(0, cursor));
    assert_eq!(
        definition["result"]["range"]["start"]["character"],
        source.find("Fact(i32 k)").unwrap()
    );
    let refs = client.request("textDocument/references", json!({"textDocument":{"uri":client.uri},"position":{"line":0,"character":cursor},"context":{"includeDeclaration":true}}));
    assert_eq!(refs["result"].as_array().unwrap().len(), 4);
    let renamed = client.rename(0, cursor, "Factorial");
    let edits = renamed["result"]["documentChanges"][0]["edits"]
        .as_array()
        .unwrap_or_else(|| panic!("{renamed}"));
    assert_eq!(edits.len(), 4);
    assert!(
        edits
            .iter()
            .all(|edit| edit["range"]["start"]["line"] == 0 && edit["newText"] == "Factorial")
    );
    client.close();
}

#[test]
fn local_function_hover_uses_the_resolved_declarations_documentation() {
    let source = r#"i32 Run() {
    Func<i32,i32> callback = Fact;
    /// This comment does not belong to Fact.
    let result = Fact(3);
    /// Local factorial.
    /// Counts down to one.
    i32 Fact(i32 k) => k <= 1 ? 1 : k * Fact(k - 1);
    return callback(result);
    /// A trailing comment is not a statement.
}
/// Global identity.
i32 Fact(i32 k) => k;
i32 Outside() => Fact(5);
"#;
    let mut client = Client::new(true, source);
    for (line, character) in [(1, 29), (3, 17), (6, 8), (6, 40)] {
        let response = client.request("textDocument/hover", client.at(line, character));
        let content = response["result"]["contents"]["value"].as_str();
        assert_eq!(
            content,
            Some("```yog-script\ni32 Fact(i32 k)\n```\n\nLocal factorial.\nCounts down to one."),
            "{line}:{character}: {response}"
        );
    }
    let global = client.request("textDocument/hover", client.at(12, 17));
    let content = global["result"]["contents"]["value"].as_str().unwrap();
    assert!(content.ends_with("Global identity."), "{global}");
    client.close();
}

#[test]
fn project_hierarchy_rename_follows_only_the_checked_interface_overload() {
    let project = Project::new("interface-family");
    project.write(
        "Contract.ys",
        "interface RenameContract { i32 Measure(i32 value); i32 Measure(string value); }",
    );
    project.write("Base.ys", "class RenameBase : RenameContract { public virtual i32 Measure(i32 value) => value; public i32 Measure(string value) => 0; public i32 Taken(i32 value) => value; }");
    project.write(
        "Derived.ys",
        "class RenameDerived : RenameBase { public override i32 Measure(i32 value) => value; }",
    );
    project.write("Explicit.ys", "class RenameExplicit : RenameContract { i32 RenameContract.Measure(i32 value) => value; public i32 Measure(string value) => 0; }");
    let source = "i32 Use(RenameContract value) => value.Measure(7); i32 Pair(RenameContract value) => value.Measure(\"x\");";
    let path = project.write(
        "Use.ys",
        "i32 Use(RenameContract value) => value.Measure(8);",
    );
    let mut client = Client::at_path(true, source, &path);
    let at = u32::try_from(source.find("Measure(7)").unwrap()).unwrap();
    let prepare = client.request("textDocument/prepareRename", client.at(0, at));
    assert_eq!(prepare["result"]["placeholder"], "Measure", "{prepare}");
    let rejected = client.rename(0, at, "Taken");
    assert_eq!(rejected["error"]["code"], -32803);
    let result = client.rename(0, at, "Evaluate");
    let changes = result["result"]["documentChanges"]
        .as_array()
        .unwrap_or_else(|| panic!("{result}"));
    assert_eq!(changes.len(), 5, "{result}");
    for change in changes {
        let edits = change["edits"].as_array().unwrap();
        assert_eq!(edits.len(), 1, "{change}");
        assert_eq!(edits[0]["newText"], "Evaluate");
    }
    client.close();
}

#[test]
fn pull_member_up_checks_closed_project_implementers_and_unsaved_utf16() {
    let project = Project::new("pull-member-up");
    let source = "/* 💡 */ interface Contract {} class Reader : Contract { public i32 Read(i32 value) => value + 1; } i32 Use(Reader reader) => reader.Read(2);";
    let path = project.write(
        "Open.ys",
        "interface Contract {} class Reader : Contract {}",
    );
    let sibling = "class Second : Contract { public i32 Read(i32 value) => value * 2; }";
    project.write("Closed.ys", sibling);
    let mut client = Client::at_path(true, source, &path);
    let at = source[..source.find("Read(i32").expect("method")]
        .encode_utf16()
        .count();
    let close = source[..source.find('}').expect("interface end")]
        .encode_utf16()
        .count();
    let params = json!({"textDocument":{"uri":client.uri},"range":{"start":{"line":0,"character":at},"end":{"line":0,"character":at+4}},"context":{"diagnostics":[],"only":["refactor.rewrite.pullMemberUp"]}});
    let result = client.request("textDocument/codeAction", params.clone());
    let actions = result["result"].as_array().expect("code actions");
    assert_eq!(actions.len(), 1, "{result}");
    assert_eq!(actions[0]["kind"], "refactor.rewrite.pullMemberUp");
    assert_eq!(
        actions[0]["edit"],
        json!({"documentChanges":[{"textDocument":{"uri":client.uri,"version":1},"edits":[{"range":{"start":{"line":0,"character":close},"end":{"line":0,"character":close}},"newText":"\n    i32 Read(i32 value);\n"}]}]})
    );
    project.write("Closed.ys", "class Second : Contract {}");
    let rejected = client.request("textDocument/codeAction", params);
    assert_eq!(rejected["result"], json!([]));
    client.close();
}
