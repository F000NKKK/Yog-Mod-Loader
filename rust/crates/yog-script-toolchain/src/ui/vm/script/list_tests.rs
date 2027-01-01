use super::*;
use yog_script_analyze::{Env, declarations};

const ROW_SCREEN: &str = r#"<Screen id="demo:rows" x:Language="YogScript" x:ViewModel="RowsViewModel">
      <ListView items="{x:Bind Rows}" key="{x:Bind Id}" selected="{x:Bind Selected, BindBack=Select}">
        <DataTemplate><Row><Label text="{x:Bind Name}" h="{x:Bind Height}" color="{x:Bind Tint}"/><Badge caption="{x:Bind vm.Title}" visible="{x:Bind Enabled}"/><Button text="mark" command="{x:Bind vm.Mark(Id)}"/></Row></DataTemplate>
        <ListView.Empty><Label text="{x:Bind Title}" h="{x:Bind Height}" bg="{x:Bind Tint}"/></ListView.Empty>
      </ListView>
    </Screen>"#;
const ROW_MODEL: &str = r#"using System.Collections.Generic;
       public record Row(i32 Id, string Name, bool Enabled, f32 Height, u32 Tint);
       public class RowsViewModel {
           public List<Row> Rows = [new Row(1, "one", true, (f32)12.5, (u32)0xFF112233), new Row(2, "two", false, (f32)0, (u32)0x80123456)];
           public string Title = "Badge";
           public f32 Height = (f32)16.25;
           public u32 Tint = (u32)0xFFFFFFFF;
           public string? Selected = null;
           public void Select(string key) { Selected = key; }
           public void Mark(i32 id) { Selected = id.ToString(); }
           public void Swap() { let first = Rows[0]; Rows[0] = Rows[1]; Rows[1] = first; }
           public void Duplicate() { Rows.Add(new Row(2, "duplicate", true, (f32)20.5, (u32)0xFFFFFFFF)); }
       }
    "#;

fn generated() -> GeneratedScript {
    generate(
        &crate::ui::yui::parse_xml(ROW_SCREEN).unwrap(),
        "Rows",
        Some("demo"),
    )
    .unwrap()
}

#[test]
fn projects_list_rows_and_component_properties_in_one_batch() {
    let generated = generated();
    let vm = declarations("RowsViewModel.ys", ROW_MODEL, Env::default());
    let others = [&vm[..]];
    let checked = yog_script_analyze::check_in(
        "Bridge.ys",
        &generated.script,
        Env {
            others: &others,
            ..Env::default()
        },
    );
    assert!(
        !checked.problems.iter().any(Diagnostic::is_error),
        "{:#?}\n{}",
        checked.problems,
        generated.script
    );
    assert!(generated.rust.contains("::yog_kit::items::ItemsHost"));
    assert!(generated.rust.contains("::yog_kit::bind::key(&(item.key))"));
    assert!(generated.rust.contains("Vec<ScriptRow0>"));
    assert!(
        generated
            .rust
            .contains("::yog_kit::bind::units(item.binding_1)")
    );
    assert!(
        generated
            .rust
            .contains("::yog_kit::bind::color(item.binding_2)")
    );
    assert!(
        generated
            .rust
            .contains("::yog_kit::bind::units(vm.binding_3)")
    );
    assert!(
        generated
            .rust
            .contains("::yog_kit::bind::color(vm.binding_4)")
    );
    assert!(generated.rust.contains("vm.dispatch_list_1(index)"));
    assert!(generated.rust.contains("vm.dispatch_list_2(index)"));
    assert!(generated.rust.contains("::yog_api::ui::component::build"));
    assert_eq!(generated.rust.matches("::yog_api::call_export").count(), 1);
    assert!(
        syn::parse_file(&generated.rust).is_ok(),
        "{}",
        generated.rust
    );
}

#[test]
fn jvm_rows_selection_and_commands_round_trip_with_stable_keys() {
    use std::process::Command;
    use yog_script_build::{JvmBuild, build_jar};

    let Some((jdk, classpath)) = super::tests::jvm_inputs() else {
        return;
    };
    let work = std::env::temp_dir().join(format!("yog-yui-rows-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let jar = work.join("rows.jar");
    let sources = [
        ("Bridge.ys".into(), generated().script),
        ("RowsViewModel.ys".into(), ROW_MODEL.into()),
    ];
    let javac = jdk.join("bin").join("javac");
    let build = JvmBuild {
        javac: &javac,
        release: 21,
        classpath: &classpath,
        package: "t",
        work: &work,
        to_server: false,
        files: None,
        mod_id: "demo",
        content: &[],
    };
    build_jar(&sources, &build, &jar).unwrap_or_else(|d| panic!("{d:#?}"));
    let main = work.join("Main.java");
    std::fs::write(&main, java_probe()).unwrap();
    let cp = std::env::join_paths(classpath.iter().chain([&jar])).unwrap();
    let output = Command::new(jdk.join("bin").join("java"))
        .args(["--class-path"])
        .arg(cp)
        .arg(main)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let hex = String::from_utf8(output.stdout).unwrap();
    let bytes = hex
        .trim()
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect::<Vec<_>>();
    check_snapshot(&bytes);
    let _ = std::fs::remove_dir_all(work);
}

fn java_probe() -> String {
    let module = module_name("Rows");
    format!(
        r#"
public class Main {{
    static t.BridgeScript.{module}.Snapshot call(java.lang.reflect.Method method, int command, String key) throws Exception {{
        return (t.BridgeScript.{module}.Snapshot)method.invoke(null, command, key);
    }}
    public static void main(String[] args) throws Exception {{
        var method = t.BridgeScript.{module}.class.getDeclaredMethod("Bindings", int.class, String.class);
        method.setAccessible(true);
        var first = call(method, 0, "");
        if (first.Binding0().size() != 2 || !first.Binding0().get(0).Key().equals("1")
            || !first.Binding0().get(0).Binding0().equals("one") || first.Binding1().Present())
            throw new AssertionError(first);
        var selected = call(method, 1, "2");
        if (!selected.Binding1().Key().equals("2")) throw new AssertionError(selected);
        t.BridgeScript.RowsViewHost.Model.Swap();
        var mark = call(method, 2, "1");
        if (!mark.Binding1().Key().equals("1") || !mark.Binding0().get(0).Key().equals("2"))
            throw new AssertionError(mark);
        t.BridgeScript.RowsViewHost.Model.Duplicate();
        var duplicate = call(method, 2, "2");
        if (!duplicate.Binding1().Key().equals("1")) throw new AssertionError(duplicate);
        var missing = call(method, 1, "999");
        if (!missing.Binding1().Key().equals("1")) throw new AssertionError(missing);
        System.out.println(java.util.HexFormat.of().formatHex(dev.yog.api.YogBus.bytes(missing)));
    }}
}}
"#
    )
}

fn check_snapshot(bytes: &[u8]) {
    #[derive(yog_data::Schema)]
    struct Row {
        index: i32,
        key: String,
        name: String,
        height: f32,
        tint: u32,
        caption: String,
        enabled: bool,
    }
    #[derive(yog_data::Schema)]
    struct Selection {
        present: bool,
        key: String,
    }
    #[derive(yog_data::Schema)]
    struct Snapshot {
        present: bool,
        rows: Vec<Row>,
        selected: Selection,
        title: String,
        height: f32,
        tint: u32,
    }
    use yog_event::Message;
    let read = Snapshot::from_bytes(bytes).expect("Java's list rows and selection decode in Rust");
    assert!(read.present && read.selected.present);
    assert_eq!(read.selected.key, "1");
    assert_eq!(read.title, "Badge");
    assert_eq!(read.height, 16.25);
    assert_eq!(read.tint, 0xFFFFFFFF);
    assert_eq!(read.rows.len(), 3);
    assert_eq!(read.rows[1].index, 1);
    assert_eq!(read.rows[1].key, "1");
    assert_eq!(read.rows[1].name, "one");
    assert_eq!(read.rows[1].height, 12.5);
    assert_eq!(read.rows[1].tint, 0xFF112233);
    assert_eq!(read.rows[1].caption, "Badge");
    assert!(read.rows[1].enabled);
}

#[test]
fn generated_native_rows_fixture_matches() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../yog-kit/tests/fixtures");
    let path = dir.join("script_rows.g.rs");
    let code = generated().rust;
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &code).unwrap();
    }
    assert_eq!(std::fs::read_to_string(path).unwrap(), code);
}

#[test]
fn keyed_row_command_parameter_rechecks_availability_after_reorder() {
    use std::process::Command;
    use yog_script_build::{JvmBuild, build_jar};
    let screen = ROW_SCREEN.replace(
        r#"command="{x:Bind vm.Mark(Id)}""#,
        r#"command="{x:Bind vm.MarkCommand}" command_parameter="{x:Bind Id}" enabled="{x:Bind Enabled}""#,
    );
    let model = ROW_MODEL.replace("using System.Collections.Generic;", "using System.Collections.Generic; using System.Input;").replace(
        "public void Mark(i32 id) { Selected = id.ToString(); }",
        r#"public readonly ICommand MarkCommand;
           public RowsViewModel() { MarkCommand = new RelayCommand(parameter => { Selected = parameter?.ToString(); }); }"#,
    );
    let generated = generate(
        &crate::ui::yui::parse_xml(&screen).unwrap(),
        "Rows",
        Some("demo"),
    )
    .unwrap();
    assert!(
        generated
            .script
            .contains("(item.Enabled) && vm.MarkCommand.CanExecute(item.Id)")
    );
    assert!(
        generated
            .script
            .contains("let parameter = item.Id; if (command.CanExecute(parameter))")
    );
    assert!(!generated.rust.contains("command_parameter"));
    let Some((jdk, classpath)) = super::tests::jvm_inputs() else {
        return;
    };
    let work = std::env::temp_dir().join(format!("yog-yui-row-command-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let jar = work.join("rows.jar");
    let sources = [
        ("Bridge.ys".into(), generated.script),
        ("RowsViewModel.ys".into(), model),
    ];
    let javac = jdk.join("bin").join("javac");
    let build = JvmBuild {
        javac: &javac,
        release: 21,
        classpath: &classpath,
        package: "t",
        work: &work,
        to_server: false,
        files: None,
        mod_id: "demo",
        content: &[],
    };
    build_jar(&sources, &build, &jar).unwrap_or_else(|d| panic!("{d:#?}"));
    let main = work.join("Main.java");
    let module = module_name("Rows");
    std::fs::write(&main,format!(r#"
public class Main {{
    static t.BridgeScript.{module}.Snapshot call(java.lang.reflect.Method method, int command, String key) throws Exception {{
        return (t.BridgeScript.{module}.Snapshot)method.invoke(null, command, key);
    }}
    public static void main(String[] args) throws Exception {{
        var method = t.BridgeScript.{module}.class.getDeclaredMethod("Bindings", int.class, String.class);
        method.setAccessible(true);
        var first = call(method, 0, "");
        if (!first.Binding0().get(0).Binding5() || first.Binding0().get(1).Binding5()) throw new AssertionError(first);
        if (call(method,2,"2").Binding1().Present()) throw new AssertionError("disabled");
        t.BridgeScript.RowsViewHost.Model.Swap();
        var mark = call(method, 2, "1");
        if (!mark.Binding1().Key().equals("1") || !mark.Binding0().get(0).Key().equals("2")) throw new AssertionError(mark);
        t.BridgeScript.RowsViewHost.Model.Duplicate();
        if (!call(method,2,"2").Binding1().Key().equals("1")) throw new AssertionError("duplicate key");
        if (!call(method,2,"999").Binding1().Key().equals("1")) throw new AssertionError("missing key");
        System.out.println("PASS");
    }}
}}
"#)).unwrap();
    let cp = std::env::join_paths(classpath.iter().chain([&jar])).unwrap();
    let output = Command::new(jdk.join("bin").join("java"))
        .args(["--class-path"])
        .arg(cp)
        .arg(main)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "PASS");
    let _ = std::fs::remove_dir_all(work);
}
