use super::*;
use yog_script_analyze::{Env, declarations};

const SCREEN: &str = r#"<Screen id="demo:workbench" x:Language="YogScript" x:ViewModel="WorkbenchViewModel">
  <Label text="{x:Bind Text}" visible="{x:Bind Visible}"/>
  <TextBox text="{x:Bind Text, Mode=TwoWay}"/>
  <Button enabled="{x:Bind Enabled}" command="{x:Bind Submit()}"/>
</Screen>"#;

const VM_SOURCE: &str = r#"
public class WorkbenchViewModel {
    public string Text = "initial";
    public bool Visible = true;
    public bool Enabled = true;
    public void Submit() {
        Text = Text + "!";
        Enabled = false;
        Visible = false;
    }
}
"#;

#[test]
fn numeric_styles_share_typed_native_conversion() {
    let source = r#"<Screen id="demo:geometry" x:Language="YogScript" x:ViewModel="Geometry">
      <Column gap="{x:Bind Gap}" min_w="{x:Bind Minimum}">
        <Label font_scale="{x:Bind Scale}" w="{x:Bind Width}" bg="{x:Bind Background}"/>
      </Column>
    </Screen>"#;
    let generated = generate(
        &crate::ui::yui::parse_xml(source).unwrap(),
        "Geometry",
        Some("demo"),
    )
    .unwrap();
    let vm = declarations(
        "Geometry.ys",
        r#"public class Geometry {
        public f32 Gap = 2.5f32;
        public f32 Minimum = 16.0f32;
        public f32 Scale = 0.75f32;
        public f32 Width = 35.5f32;
        public u32 Background = 0xFF112233;
    }"#,
        Env::default(),
    );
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
        "{:#?}",
        checked.problems
    );
    assert_eq!(
        generated.rust.matches("::yog_kit::bind::number(").count(),
        3
    );
    assert_eq!(generated.rust.matches("::yog_kit::bind::units(").count(), 1);
    assert_eq!(generated.rust.matches("::yog_kit::bind::color(").count(), 1);
    assert!(generated.rust.contains("u.relayout()"));
    assert!(generated.rust.contains("u.repaint()"));
    assert!(syn::parse_file(&generated.rust).is_ok());
}

#[test]
fn language_selector_preserves_legacy_rust() {
    let source = r#"<Screen id="demo:workbench" x:ViewModel="WorkbenchViewModel"><Label text="{x:Bind Text}"/></Screen>"#;
    let explicit = source.replace("<Screen ", "<Screen x:Language=\"Rust\" ");
    let old = crate::ui::yui::generate_for(source, "Workbench", Some("demo"))
        .unwrap()
        .0;
    let selected = crate::ui::yui::generate_for(&explicit, "Workbench", Some("demo"))
        .unwrap()
        .0;
    assert_eq!(old, selected);
    let unknown = source.replace("<Screen ", "<Screen x:Language=\"Unknown\" ");
    assert!(
        crate::ui::yui::generate_for(&unknown, "Workbench", Some("demo"))
            .unwrap_err()
            .to_string()
            .contains("unknown x:Language")
    );
}

fn generated() -> GeneratedScript {
    let root = crate::ui::yui::parse_xml(SCREEN).unwrap();
    generate(&root, "Workbench", Some("demo")).unwrap()
}

#[test]
fn typed_script_generated_from_bindings_checks_in_project() {
    let generated = generated();
    let vm = declarations("WorkbenchViewModel.ys", VM_SOURCE, Env::default());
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
    assert!(
        generated
            .rust
            .contains("let Some(snapshot) = vm.invoke(0, String::new())")
    );
    assert!(generated.rust.contains("::yog_kit::ViewEvent::TextChanged"));
    assert!(generated.rust.contains("vm.set_1(text)"));
    assert!(generated.rust.contains("vm.dispatch_2()"));
    assert!(
        generated
            .rust
            .contains("::yog_kit::bind::flag(vm.binding_1)")
    );
    assert_eq!(generated.rust.matches("::yog_api::call_export").count(), 1);
    assert!(
        syn::parse_file(&generated.rust).is_ok(),
        "{}",
        generated.rust
    );
}

#[test]
fn jvm_snapshot_and_events_share_a_single_typed_frame() {
    use std::process::Command;
    use yog_script_build::{JvmBuild, build_jar};

    let Some((jdk, classpath)) = jvm_inputs() else {
        return;
    };
    let work = std::env::temp_dir().join(format!("yog-yui-jvm-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let jar = work.join("view.jar");
    let generated = generated();
    let sources = [
        ("Bridge.ys".into(), generated.script.clone()),
        ("WorkbenchViewModel.ys".into(), VM_SOURCE.into()),
        ("Workbench.ys".into(), "public static class Workbench { public static bool Open() => WorkbenchViewHost.Open(); public static bool Close() => WorkbenchViewHost.Close(); public static void Load(string text) { let mut vm = WorkbenchViewHost.Model; vm.Text = text; } }".into()),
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
    #[derive(yog_data::Schema)]
    struct Request {
        operation: i32,
        text: String,
    }
    use yog_event::Message;
    let input = Request {
        operation: 1,
        text: "typed".into(),
    }
    .to_bytes();
    let request = input.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let module = module_name("Workbench");
    let source = format!(
        r#"
public class Main {{
    public static void main(String[] args) throws Exception {{
        var method = t.BridgeScript.{module}.class.getDeclaredMethod("Bindings", int.class, String.class);
        method.setAccessible(true);
        t.WorkbenchScript.Workbench.Load("initial");
        var first = (t.BridgeScript.{module}.Snapshot)method.invoke(null, 0, "");
        var request = dev.yog.api.YogBus.fromBytes(java.util.HexFormat.of().parseHex("{request}"),
             t.BridgeScript.{module}.BindingsRequest.class);
        var change = (t.BridgeScript.{module}.Snapshot)method.invoke(null, request.operation(), request.text());
        var click = (t.BridgeScript.{module}.Snapshot)method.invoke(null, 2, "");
        if (!first.Binding0().equals("initial") || !first.Binding1() || !first.Binding3())
            throw new AssertionError(first);
        if (!change.Binding0().equals("typed") || !change.Binding2().equals("typed"))
            throw new AssertionError(change);
        if (!click.Binding0().equals("typed!") || click.Binding1() || click.Binding3())
            throw new AssertionError(click);
        System.out.println(java.util.HexFormat.of().formatHex(dev.yog.api.YogBus.bytes(click)));
    }}
}}
"#
    );
    std::fs::write(&main, source).unwrap();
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
    #[derive(yog_data::Schema)]
    struct Snapshot {
        present: bool,
        label: String,
        visible: bool,
        text: String,
        enabled: bool,
    }
    let read = Snapshot::from_bytes(&bytes).expect("Java's typed record must decode in Rust");
    assert!(read.present);
    assert_eq!(read.label, "typed!");
    assert_eq!(read.text, "typed!");
    assert!(!read.visible && !read.enabled);
    let _ = std::fs::remove_dir_all(work);
}

#[test]
fn native_generated_fixture_matches() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../yog-kit/tests/fixtures");
    let file = dir.join("script_workbench.g.rs");
    let code = generated().rust;
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&file, &code).unwrap();
    }
    assert_eq!(std::fs::read_to_string(file).unwrap(), code);
}

#[test]
fn project_generation_registers_script_views_and_prunes_stale_companions() {
    let dir = std::env::temp_dir().join(format!("yog-yui-script-project-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src/Views")).unwrap();
    std::fs::write(dir.join("yog.toml"), "[mod]\nid='demo'\n").unwrap();
    let screen = dir.join("src/Views/Workbench.yui");
    std::fs::write(&screen, SCREEN).unwrap();
    std::fs::write(dir.join("src/WorkbenchViewModel.ys"), VM_SOURCE).unwrap();
    let generated = crate::ui::yui::generate_all(&dir).unwrap();
    assert_eq!(generated.screens, 1);
    let output = dir.join(yog_ids::project::GENERATED);
    let script_path = output.join(format!(
        "{}{}",
        module_name("Views/Workbench"),
        crate::ui::yui::SCRIPT_EXT
    ));
    assert!(script_path.is_file());
    assert!(output.join("Views/Workbench.g.rs").is_file());
    crate::project::script_lib::write(&dir, false, crate::script::native::NativeUnit::Absent)
        .unwrap();
    let native = std::fs::read_to_string(crate::project::script_lib::root_file(&dir)).unwrap();
    assert!(native.contains("Views/Workbench.g.rs"));
    assert!(native.contains("::register(registry)"));
    // The optional native host runs before the Script-backed view without
    // suppressing the adapter or duplicating Script registration.
    std::fs::create_dir_all(dir.join("src/native")).unwrap();
    std::fs::write(
        dir.join("src/native/mod.rs"),
        "pub(super) fn register(_: &mut yog_api::Registry) {}",
    )
    .unwrap();
    crate::project::script_lib::write(&dir, false, crate::script::native::NativeUnit::Registered)
        .unwrap();
    let mixed = std::fs::read_to_string(crate::project::script_lib::root_file(&dir)).unwrap();
    let view = module_name("Views/Workbench").to_ascii_lowercase();
    assert!(
        mixed
            .find("\n        yog_script_native::register(registry);")
            .unwrap()
            < mixed.find("\n        native::register(registry);").unwrap()
    );
    assert!(
        mixed.find("\n        native::register(registry);").unwrap()
            < mixed
                .find(&format!("\n        {view}::register(registry);"))
                .unwrap()
    );
    std::fs::write(
        dir.join("src/native/entrypoint.rs"),
        "pub(super) fn register(_: &mut yog_api::Registry, _: impl FnMut(&mut yog_api::Registry)) {}",
    ).unwrap();
    crate::project::script_lib::write(&dir, false, crate::script::native::NativeUnit::Registered)
        .unwrap();
    let owned = std::fs::read_to_string(crate::project::script_lib::root_file(&dir)).unwrap();
    // A custom host owns the view registration; its adapter still exists
    // for the ordinary ui_include! mechanism, but must not be duplicated.
    assert!(output.join("Views/Workbench.g.rs").is_file());
    assert!(!owned.contains("Views/Workbench.g.rs"));
    assert!(!owned.contains(&format!("{view}::register(registry)")));
    assert!(owned.contains("native_entrypoint::register(registry,"));
    std::fs::remove_file(dir.join("src/native/entrypoint.rs")).unwrap();
    std::fs::remove_file(dir.join("src/native/mod.rs")).unwrap();
    // x:Class alone selects Yog Script in both code generation and the
    // registration of a script-only native crate.
    std::fs::write(&screen, CODE_BEHIND_SCREEN).unwrap();
    crate::ui::yui::generate_all(&dir).unwrap();
    crate::project::script_lib::write(&dir, false, crate::script::native::NativeUnit::Absent)
        .unwrap();
    let native = std::fs::read_to_string(crate::project::script_lib::root_file(&dir)).unwrap();
    assert!(native.contains("Views/Workbench.g.rs") && native.contains("::register(registry)"));
    assert!(
        std::fs::read_to_string(&script_path)
            .unwrap()
            .contains("CodeBehind")
    );
    // Explicit ownership does not change either generated binding. The
    // canonical Mod.ys root must not register the manually owned adapter.
    let rust_before = std::fs::read(output.join("Views/Workbench.g.rs")).unwrap();
    let script_before = std::fs::read(&script_path).unwrap();
    let manual = CODE_BEHIND_SCREEN.replacen("<Screen ", "<Screen x:Registration=\"Manual\" ", 1);
    std::fs::write(&screen, &manual).unwrap();
    crate::ui::yui::generate_all(&dir).unwrap();
    assert_eq!(
        std::fs::read(output.join("Views/Workbench.g.rs")).unwrap(),
        rust_before
    );
    assert_eq!(std::fs::read(&script_path).unwrap(), script_before);
    crate::project::script_lib::write(
        &dir,
        false,
        crate::script::native::NativeUnit::ScriptRoot { registered: true },
    )
    .unwrap();
    let root = std::fs::read_to_string(crate::project::script_lib::root_file(&dir)).unwrap();
    assert!(root.contains("YsMod::ys_Register"));
    assert!(!root.contains("Views/Workbench.g.rs"));
    assert!(!root.contains(&format!("\n        {view}::register(registry)")));
    let invalid = manual.replace("Manual", "Sometimes");
    std::fs::write(&screen, invalid).unwrap();
    assert!(crate::ui::yui::generate_all(&dir).is_err());
    let rust_owned = r#"<Screen id="demo:native" x:Registration="Manual"/>"#;
    std::fs::write(&screen, rust_owned).unwrap();
    assert!(crate::ui::yui::generate_all(&dir).is_err());
    std::fs::remove_file(screen).unwrap();
    crate::ui::yui::generate_all(&dir).unwrap();
    assert!(!script_path.exists());
    assert!(!output.join("Views/Workbench.g.rs").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

pub(super) fn jvm_inputs() -> Option<(std::path::PathBuf, Vec<std::path::PathBuf>)> {
    use std::path::PathBuf;
    let jar = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../java-api/build/libs/yog-java-api.jar");
    let classpath: Vec<_> = if let Some(paths) = std::env::var_os("YOG_YUI_TEST_CLASSPATH") {
        std::env::split_paths(&paths).collect()
    } else if jar.is_file() {
        vec![jar]
    } else {
        assert!(
            std::env::var_os("YOG_REQUIRE_JVM_TESTS").is_none(),
            "build the Java API before running JVM tests"
        );
        eprintln!("SKIPPED: Java API not built");
        return None;
    };
    let jdk = PathBuf::from(
        std::env::var_os("YOG_TEST_JDK")
            .or_else(|| std::env::var_os("JAVA_HOME"))
            .expect("JAVA_HOME for YUI JVM test"),
    );
    Some((jdk, classpath))
}

#[test]
fn command_property_combines_availability_and_rechecks_at_dispatch() {
    use std::process::Command;
    use yog_script_build::{JvmBuild, build_jar};
    let source = r#"<Screen id="demo:command" x:Language="YogScript" x:ViewModel="CommandViewModel">
      <Button enabled="{x:Bind Allowed}" command="{x:Bind SaveCommand}"/>
      <Button enabled="{x:Bind Allowed}" command="{x:Bind ApplyCommand}" command_parameter="{x:Bind ReadParameter()}"/>
      <Label text="{x:Bind Text}"/>
    </Screen>"#;
    let vm = r#"using System.Input;
public class CommandViewModel {
    public bool Allowed = true;
    public i32 Count = 0;
    private readonly ICommand save;
    private readonly ICommand apply;
    public i32 CommandReads = 0;
    public ICommand SaveCommand { get { CommandReads += 1; return save; } }
    public ICommand ApplyCommand { get { CommandReads += 1; return apply; } }
    public i32 Target = 7;
    public i32 Reads = 0;
    public string Applied = "";
    public CommandViewModel() {
        save = new RelayCommand(parameter => { Count += 1; }, parameter => Count < 2);
        apply = new RelayCommand(parameter => { Applied = parameter?.ToString() ?? "missing"; },
            parameter => parameter != null && parameter.ToString() == "7");
    }
    public i32 ReadParameter() { Reads += 1; return Target; }
    public string Text => Count + "";
}"#;
    let root = crate::ui::yui::parse_xml(source).unwrap();
    let generated = generate(&root, "Command", Some("demo")).unwrap();
    assert!(
        generated
            .script
            .contains("(vm.Allowed) && vm.SaveCommand.CanExecute(null)")
    );
    assert!(generated.script.contains("if (vm.Allowed) { System.Input.ICommand command = vm.SaveCommand; if (command.CanExecute(null)) { command.Execute(null); } }"));
    assert!(
        generated
            .script
            .contains("(vm.Allowed) && vm.ApplyCommand.CanExecute(vm.ReadParameter())")
    );
    assert!(generated.script.contains("if (vm.Allowed) { System.Input.ICommand command = vm.ApplyCommand; let parameter = vm.ReadParameter(); if (command.CanExecute(parameter)) { command.Execute(parameter); } }"));
    assert!(!generated.rust.contains("command_parameter"));
    assert!(
        generated
            .rust
            .contains("::yog_kit::bind::flag(vm.binding_0)")
    );
    let vm_decls = declarations("CommandViewModel.ys", vm, Env::default());
    let checked = yog_script_analyze::check_in(
        "Bridge.ys",
        &generated.script,
        Env {
            others: &[&vm_decls],
            ..Env::default()
        },
    );
    assert!(
        !checked.problems.iter().any(Diagnostic::is_error),
        "{:#?}\n{}",
        checked.problems,
        generated.script
    );
    let Some((jdk, classpath)) = jvm_inputs() else {
        return;
    };
    let work = std::env::temp_dir().join(format!("yog-yui-command-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let jar = work.join("command.jar");
    let sources = [
        ("Bridge.ys".into(), generated.script.clone()),
        ("CommandViewModel.ys".into(), vm.into()),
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
    let module = module_name("Command");
    std::fs::write(&main,format!(r#"
public class Main {{
    public static void main(String[] args) throws Exception {{
        var method = t.BridgeScript.{module}.class.getDeclaredMethod("Bindings", int.class, String.class);
        method.setAccessible(true);
        var vm = t.BridgeScript.CommandViewHost.Model;
        var initial = (t.BridgeScript.{module}.Snapshot)method.invoke(null,0, "");
        if(!initial.Binding0() || !initial.Binding1() || !initial.Binding2().equals("0")) throw new AssertionError(initial);
        vm.Allowed = false;
        var commandReads = vm.CommandReads;
        var parameterReads = vm.Reads;
        var denied = (t.BridgeScript.{module}.Snapshot)method.invoke(null,1, "");
        var deniedParameter = (t.BridgeScript.{module}.Snapshot)method.invoke(null,2, "");
        if(denied.Binding0() || !denied.Binding2().equals("0") || deniedParameter.Binding1()
            || vm.CommandReads != commandReads || vm.Reads != parameterReads) throw new AssertionError("disabled dispatch evaluated command or parameter");
        vm.Allowed = true;
        var first = (t.BridgeScript.{module}.Snapshot)method.invoke(null,1, "");
        var second = (t.BridgeScript.{module}.Snapshot)method.invoke(null,1, "");
        var stale = (t.BridgeScript.{module}.Snapshot)method.invoke(null,1, "");
        if(!first.Binding0() || !first.Binding2().equals("1") || second.Binding0() || !second.Binding2().equals("2") || stale.Binding0() || !stale.Binding2().equals("2")) throw new AssertionError(stale);
        vm.Target = 9;
        var before = vm.Reads;
        var blockedParameter = (t.BridgeScript.{module}.Snapshot)method.invoke(null,2, "");
        if(blockedParameter.Binding1() || !vm.Applied.equals("") || vm.Reads != before + 2) throw new AssertionError(blockedParameter);
        vm.Target = 7;
        before = vm.Reads;
        var applied = (t.BridgeScript.{module}.Snapshot)method.invoke(null,2, "");
        if(!applied.Binding1() || !vm.Applied.equals("7") || vm.Reads != before + 2) throw new AssertionError(applied);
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
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn command_parameter_rejects_unpaired_or_non_one_way_bindings() {
    for button in [
        r#"<Button command_parameter="{x:Bind Target}"/>"#,
        r#"<Button command="{x:Bind Submit()}" command_parameter="{x:Bind Target}"/>"#,
        r#"<Button command="{x:Bind SubmitCommand}" command_parameter="raw"/>"#,
        r#"<Button command="{x:Bind SubmitCommand}" command_parameter="{x:Bind Target, Mode=TwoWay}"/>"#,
    ] {
        let xml = format!(
            r#"<Screen id="demo:command" x:Language="YogScript" x:ViewModel="CommandViewModel">{button}</Screen>"#
        );
        let root = crate::ui::yui::parse_xml(&xml).unwrap();
        let err = generate(&root, "Command", Some("demo"))
            .err()
            .expect("invalid parameter");
        assert!(
            err.to_string().contains("command_parameter"),
            "{button}: {err}"
        );
    }
}

const CODE_BEHIND_SCREEN: &str = r#"<Screen id="demo:class" x:Class="WorkbenchView" x:ViewModel="WorkbenchViewModel">
    <Label text="{x:Bind Text}"/>
    <TextBox text="{x:Bind Text}" on_change="Changed" on_submit="Submitted"/>
    <Button enabled="{x:Bind Enabled}" on_click="Submit"/>
</Screen>"#;
const CODE_BEHIND_SOURCE: &str = r#"
public class WorkbenchView {
    private readonly WorkbenchViewModel _model;
    public WorkbenchView(WorkbenchViewModel model) { _model = move model; }
    public void Changed(string text) { _model.Text = text; }
    public void Submitted(string text) { _model.Text = text; }
    public void Submit() { _model.Submit(); }
}
"#;

#[test]
fn code_behind_handlers_and_view_model_share_the_checked_instance() {
    let (native, script, _) =
        crate::ui::yui::generate_sources(CODE_BEHIND_SCREEN, "ClassView", Some("demo"), &[])
            .unwrap();
    let script = script.unwrap();
    assert!(script.contains("WorkbenchViewModel Model = new WorkbenchViewModel()"));
    assert!(script.contains("WorkbenchView CodeBehind = new WorkbenchView(Model)"));
    assert!(script.contains("view.Changed(text);"));
    assert!(script.contains("view.Submit();"));
    assert!(native.contains(
        "ViewEvent::TextSubmitted { slot: 0, text } => {\n                vm.submit_3(text);"
    ));
    assert!(script.contains("if (operation == 3) { view.Submitted(text); }"));
    assert!(native.contains("vm.set_1(text)"));
    assert!(native.contains("vm.dispatch_2()"));
    assert_eq!(native.matches("::yog_api::call_export").count(), 1);
    let model = declarations("WorkbenchViewModel.ys", VM_SOURCE, Env::default());
    let view = declarations("WorkbenchView.ys", CODE_BEHIND_SOURCE, Env::default());
    let checked = yog_script_analyze::check_in(
        "ClassView.ys",
        &script,
        Env {
            others: &[&model, &view],
            ..Env::default()
        },
    );
    assert!(
        !checked.problems.iter().any(Diagnostic::is_error),
        "{:#?}\n{script}",
        checked.problems
    );
}

#[test]
fn bare_code_behind_selects_script_and_invalid_event_attributes_are_rejected() {
    let bare = r#"<Screen id="demo:bare" x:Class="WorkbenchViewModel"><Button on_click="Submit"/></Screen>"#;
    let (_, script, _) = crate::ui::yui::generate_sources(bare, "Bare", Some("demo"), &[]).unwrap();
    let script = script.unwrap();
    assert!(script.contains("WorkbenchViewModel CodeBehind = Model"));
    let model = declarations("WorkbenchViewModel.ys", VM_SOURCE, Env::default());
    let checked = yog_script_analyze::check_in(
        "Bare.ys",
        &script,
        Env {
            others: &[&model],
            ..Env::default()
        },
    );
    assert!(
        !checked.problems.iter().any(Diagnostic::is_error),
        "{:#?}\n{script}",
        checked.problems
    );
    for invalid in [
        r#"<Screen id="t:s" x:Class="Vm" x:Language="Rust"/>"#,
        r#"<Screen id="t:s" x:Class=""/>"#,
        r#"<Screen id="t:s" x:Class="Vm" x:ViewModel="Vm"/>"#,
        r#"<Screen id="t:s" x:Class="Vm"><Button on_click="Submit()"/></Screen>"#,
        r#"<Screen id="t:s" x:Class="Vm"><Button on_click="Submit" command="{x:Bind Submit()}"/></Screen>"#,
        r#"<Screen id="t:s" x:Class="Vm"><TextBox on_change="Changed"/></Screen>"#,
        r#"<Screen id="t:s" x:Class="Vm"><TextBox on_change="Changed" text="{x:Bind Text, BindBack=Other}"/></Screen>"#,
        r#"<Screen id="t:s" x:Class="Vm"><Button on_submit="Submit"/></Screen>"#,
        r#"<Screen id="t:s" x:Class="Vm"><TextBox on_submit="Submit()"/></Screen>"#,
        r#"<Screen id="t:s" x:Class="Vm"><TextBox on_submit="Submit" command="{x:Bind Submit()}"/></Screen>"#,
        r#"<Screen id="t:s" x:Class="Vm"><TextBox on_submit="Submit" command_parameter="{x:Bind Text}"/></Screen>"#,
        r#"<Screen id="t:s" x:Language="YogScript" x:ViewModel="Vm"><TextBox on_submit="Submit"/></Screen>"#,
    ] {
        assert!(
            crate::ui::yui::generate_sources(invalid, "Invalid", Some("demo"), &[]).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn code_behind_executes_on_the_real_jvm_with_native_snapshot_schema() {
    use std::process::Command;
    use yog_script_build::{JvmBuild, build_jar};
    let Some((jdk, classpath)) = jvm_inputs() else {
        return;
    };
    let (_, script, _) =
        crate::ui::yui::generate_sources(LIFECYCLE_SCREEN, "ClassView", Some("demo"), &[]).unwrap();
    let sources = [
        ("Bridge.ys".into(), script.unwrap()),
        ("WorkbenchViewModel.ys".into(), VM_SOURCE.into()),
        ("WorkbenchView.ys".into(), CODE_BEHIND_SOURCE.replace("public void Submit()", "public void Opened() { _model.Text = \"opened\"; _model.Enabled = true; } public void Closed() { _model.Text = \"closed\"; } public void Submit()")),
    ];
    let work = std::env::temp_dir().join(format!("yog-class-view-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let jar = work.join("class.jar");
    let javac = jdk.join("bin/javac");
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
    let module = module_name("ClassView");
    let main = work.join("Main.java");
    std::fs::write(&main,format!(r#"public class Main {{
        public static void main(String[] args) throws Exception {{
            var method=t.BridgeScript.{module}.class.getDeclaredMethod("Bindings",int.class,String.class);
            method.setAccessible(true);
            var a=(t.BridgeScript.{module}.Snapshot)method.invoke(null,0,"");
            var opened=(t.BridgeScript.{module}.Snapshot)method.invoke(null,4,"");
            var b=(t.BridgeScript.{module}.Snapshot)method.invoke(null,1,"edited");
            var submitted=(t.BridgeScript.{module}.Snapshot)method.invoke(null,3,"enter");
            var c=(t.BridgeScript.{module}.Snapshot)method.invoke(null,2,"");
            if(!a.Binding0().equals("initial") || !a.Binding2() || !b.Binding0().equals("edited") || !b.Binding1().equals("edited") || !submitted.Binding0().equals("enter") || !c.Binding0().equals("enter!") || c.Binding2()) throw new AssertionError(c);
            var closed=(t.BridgeScript.{module}.Snapshot)method.invoke(null,5,"");
            var reopened=(t.BridgeScript.{module}.Snapshot)method.invoke(null,4,"");
            if(!opened.Binding0().equals("opened") || !closed.Binding0().equals("closed") || !reopened.Binding0().equals("opened") || !reopened.Binding2()) throw new AssertionError(reopened);
            System.out.print(java.util.HexFormat.of().formatHex(dev.yog.api.YogBus.bytes(c)));
        }}
    }}"#)).unwrap();
    let cp = std::env::join_paths(classpath.iter().chain([&jar])).unwrap();
    let output = Command::new(jdk.join("bin/java"))
        .arg("--class-path")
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
    #[derive(yog_data::Schema)]
    struct Snapshot {
        present: bool,
        label: String,
        text: String,
        enabled: bool,
    }
    use yog_event::Message;
    let read = Snapshot::from_bytes(&bytes).unwrap();
    assert!(read.present);
    assert_eq!(read.label, "enter!");
    assert_eq!(read.text, "enter!");
    assert!(!read.enabled);
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn submit_without_a_binding_is_typed_and_does_not_accept_wrong_payload() {
    let source = r#"<Screen id="t:s" x:Class="View"><TextBox text="initial" on_submit="Submitted"/></Screen>"#;
    let (native, script, _) =
        crate::ui::yui::generate_sources(source, "SubmitView", Some("demo"), &[]).unwrap();
    let script = script.unwrap();
    assert!(native.contains("vm.submit_1(text);"));
    assert!(script.contains("view.Submitted(text);"));
    for (parameter, should_fail) in [("string", false), ("i32", true)] {
        let authored =
            format!("public class View {{ public void Submitted({parameter} payload) {{ }} }}");
        let view = declarations("View.ys", &authored, Env::default());
        let checked = yog_script_analyze::check_in(
            "Bridge.ys",
            &script,
            Env {
                others: &[&view],
                ..Env::default()
            },
        );
        assert_eq!(
            checked.problems.iter().any(Diagnostic::is_error),
            should_fail,
            "{:#?}",
            checked.problems
        );
    }
}

const LIFECYCLE_SCREEN: &str = r#"<Screen id="demo:lifecycle" x:Class="WorkbenchView" x:ViewModel="WorkbenchViewModel" on_open="Opened" on_close="Closed">
    <Label text="{x:Bind Text}"/>
    <TextBox text="{x:Bind Text}" on_change="Changed" on_submit="Submitted"/>
    <Button enabled="{x:Bind Enabled}" on_click="Submit"/>
</Screen>"#;

#[test]
fn lifecycle_operations_append_after_widget_handlers() {
    let (native, script, _) =
        crate::ui::yui::generate_sources(LIFECYCLE_SCREEN, "Lifecycle", Some("demo"), &[]).unwrap();
    let script = script.unwrap();
    for (number, statement) in [
        (1, "Changed(text)"),
        (2, "Submit()"),
        (3, "Submitted(text)"),
        (4, "Opened()"),
        (5, "Closed()"),
    ] {
        assert!(
            script.contains(&format!(
                "if (operation == {number}) {{ view.{statement}; }}"
            )),
            "{script}"
        );
    }
    assert!(native.contains("fn on_open(&mut self, _cx: &mut ::yog_kit::Cx<'_, Self>) { let _ = self.invoke(4, String::new()); }"));
    assert!(native.contains("fn on_close(&mut self, _cx: &mut ::yog_kit::Cx<'_, Self>) { let _ = self.invoke(5, String::new()); }"));
    assert_eq!(native.matches("::yog_api::call_export").count(), 1);
    assert!(syn::parse_file(&native).is_ok());
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-kit/tests/fixtures/script_lifecycle.g.rs");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&file, &native).unwrap();
    }
    assert_eq!(std::fs::read_to_string(file).unwrap(), native);
}

#[test]
fn lifecycle_is_only_available_to_root_code_behind() {
    for invalid in [
        r#"<Screen id="t:s" x:Class="Vm" on_open="Open()"/>"#,
        r#"<Screen id="t:s" x:Language="YogScript" x:ViewModel="Vm" on_close="Close"/>"#,
        r#"<Screen id="t:s" x:ViewModel="Vm" on_open="Open"/>"#,
        r#"<Screen id="t:s" on_open="Open"/>"#,
        r#"<Screen id="t:s" x:Class="Vm"><Column><Label on_close="Close"/></Column></Screen>"#,
        r#"<Component id="t:c" on_close="Close"/>"#,
    ] {
        assert!(
            crate::ui::yui::generate_sources(invalid, "Invalid", Some("demo"), &[]).is_err(),
            "{invalid}"
        );
    }
    let source = r#"<Screen id="t:s" x:Class="Vm" on_close="Closed"/>"#;
    let (native, script, _) =
        crate::ui::yui::generate_sources(source, "Solo", Some("demo"), &[]).unwrap();
    assert!(!native.contains("fn on_open("));
    assert!(native.contains("fn on_close("));
    let script = script.unwrap();
    for (parameter, should_fail) in [("", false), ("i32 payload", true)] {
        let authored = format!("public class Vm {{ public void Closed({parameter}) {{ }} }}");
        let view = declarations("Vm.ys", &authored, Env::default());
        let checked = yog_script_analyze::check_in(
            "Bridge.ys",
            &script,
            Env {
                others: &[&view],
                ..Env::default()
            },
        );
        assert_eq!(
            checked.problems.iter().any(Diagnostic::is_error),
            should_fail,
            "{:#?}",
            checked.problems
        );
    }
}
