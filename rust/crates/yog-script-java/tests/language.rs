//! The language's own constructs compiled to Java: `with`, `ref` and
//! `out`, lambdas and method groups, generics kept, built-in macros,
//! quantities, `async` methods.

mod support;
use support::java;

/// `with`: a record made again of its components, a struct's copy set.
#[test]
fn with_makes_a_changed_copy() {
    let src = "record Pos(i32 X, i32 Y) {\n    public string Tag = \"t\";\n}\n\
               struct Pt {\n    public i32 X;\n}\n\
               Pos F(Pos p) => p with { Y = 64 };\nPt G(Pt p) => p with { X = 2 };\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "return new Pos($t1.X(), $t2, $t1.Tag());",
        "var $t3 = p.copy();",
        "$t3.X = $t4;",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// `ref` and `out`: a parameter a cell, an argument a cell of its place,
/// given back after the call.
#[test]
fn ref_and_out_pass_cells() {
    let src = "void Bump(ref i32 x) {\n    x += 1;\n}\n\
               bool Get(out i32 v) {\n    v = 2;\n    return true;\n}\n\
               i32 F() {\n    let mut a = 1;\n    Bump(ref a);\n    if (Get(out let v)) {\n        return a + v;\n    }\n    return a;\n}\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "public static void Bump(dev.yog.script.Ref<Integer> x) {",
        "x.value += 1;",
        "Bump($t1 = new dev.yog.script.Ref<>(a));",
        "a = $t1.value;",
        "int v;",
        "if (dev.yog.script.Ys.before(Get($t2 = new dev.yog.script.Ref<>()), v = $t2.value)) {",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// A trailing block lambda: `it` its parameter, its last expression its value.
#[test]
fn block_lambdas_give_their_last_value() {
    let src = "i32 Apply(i32 x, Func<i32, i32> f) => f(x);\n\
               i32 F() => Apply(4) {\n    let y = it + 1;\n    y * y\n};\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "Apply(4, (it) -> {",
        "final var y = (it + 1);",
        "return (y * y);",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// A method group: a name a lambda calling it, a member Java's reference.
#[test]
fn method_groups_are_delegates() {
    let src = "class Calc {\n    public i32 Times(i32 x) => x;\n    public static i32 Plus(i32 x) => x;\n}\n\
               i32 Twice(i32 x) => x * 2;\n\
               i32 F(Calc c) {\n    Func<i32, i32> f = Twice;\n    Func<i32, i32> g = c.Times;\n    Func<i32, i32> h = Calc.Plus;\n    return f(1) + g(2) + h(3);\n}\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "f = ($t1) -> Twice($t1);",
        "g = c::Times;",
        "h = Calc::Plus;",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// Generics kept: a method's type parameters handed to it, a type's read
/// off its object.
#[test]
fn type_parameters_are_values() {
    let src = "class Box<T> {\n    public string Kind() => typeof(T).Name;\n}\n\
               string Name<T>() => typeof(T).Name;\nstring F() => Name<i32>();\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "dev.yog.script.Type.argument(this, Box.class, 0).Name()",
        "public static <T> String Name(dev.yog.script.Type $typeT) {",
        "return $typeT.Name();",
        "Name(dev.yog.script.Type.Of(dev.yog.script.host.Int32.class))",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// The built-in macros: runtime helpers; `dbg!` shows its expression as written.
#[test]
fn builtin_macros_are_helpers() {
    let src = "i32 F(i32 rate) {\n    assert!(rate > 0);\n    assert_eq!(rate, 2);\n    return dbg!(rate * 2);\n}\n\
               void G() {\n    todo!();\n}\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "dev.yog.script.Ys.check((rate > 0), \"assertion failed\", \"Sample.ys:2\");",
        "dev.yog.script.Ys.checkEq(rate, 2, \"Sample.ys:3\");",
        "dev.yog.script.Ys.dbg((rate * 2), \"rate * 2\", \"Sample.ys:4\")",
        "dev.yog.script.Ys.panic(\"not done yet\", \"Sample.ys:7\");",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// Quantities: numbers of their unit, a multiple of seconds as seconds.
#[test]
fn units_are_numbers_of_their_unit() {
    let src =
        "f64 T(Ticks t) => t;\nf64 S(Seconds s) => s;\nf64 F() => T(20t) + S(250ms) + S(2m);\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "public static double T(double t) {",
        "T(20)",
        "S(0.25)",
        "S(120.0)",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// An `async` method: a machine of states, its locals across a wait its
/// fields, each `await` a state it goes on from.
#[test]
fn async_methods_are_machines() {
    let src = "using System.Threading.Tasks;\n\
               async Task<i32> F(i32 n) {\n    let x = n + 1;\n    await Task.Delay(1s);\n    return x;\n}\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "public static dev.yog.script.threading.tasks.Task1<Integer> F(int n) {",
        "extends dev.yog.script.threading.tasks.Async<Integer> {",
        "int n$p;",
        "x$v1 = (n$p + 1);",
        "if ($suspend($t1)) return;",
        "case 2:",
        "if (true) { $finish(x$v1); return; }",
        ".n$p = n;",
        "return $m$t2.$task();",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// An `await` only some paths reach: its value a field, the path not taken
/// jumped past.
#[test]
fn an_await_some_paths_reach_is_jumped_past() {
    let src = "using System.Threading.Tasks;\n\
               async Task<bool> Yes() {\n    await Task.Yield();\n    return true;\n}\n\
               async Task<bool> F(bool a) => a && await Yes();\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in ["= a$p;", "if (!$t", ") if (true) { $state = ", ".Result();"] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// `event`s: an `Event` of handlers, a method's removed by its key; a bus
/// one listened to and emitted; a `[Provide]` method answering when the
/// mods load.
#[test]
fn events_are_handlers() {
    let src = "using Yog.Native;\n\
               record Overloaded(i64 Energy);\n\
               [Event(\"charge:overloaded\")]\npublic static event Action<Overloaded> Overloads;\n\
               [Provide(\"charge:double\")]\nstatic i64 Double(i64 x) => x * 2;\n\
               class Button {\n    public event Action<string> Clicked;\n    public void Click() => Clicked(\"me\");\n    public void Saw(string s) { }\n}\n\
               void F(Overloaded o) {\n    let mut b = new Button();\n    b.Clicked += b.Saw;\n    b.Clicked -= b.Saw;\n    Overloads += e => { };\n    Overloads.Invoke(o);\n}\n";
    let checked = yog_script_analyze::check("Sample.ys", src);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let class = yog_script_java::compile("Sample.ys", src, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"));
    let out = class.source;
    for want in [
        "public final dev.yog.script.Event<dev.yog.script.Action1<String>> Clicked = new dev.yog.script.Event<>();",
        // Raised by the file's raiser of its signature: no lambda, its
        // arguments computed once.
        "$raise1(Clicked, \"me\")",
        "private static void $raise1(dev.yog.script.Event<dev.yog.script.Action1<String>> ",
        ".handlers();",
        "b.Clicked.add(java.util.List.of(b, \"Saw#0\"), b::Saw);",
        "b.Clicked.remove(java.util.List.of(b, \"Saw#0\"));",
        "dev.yog.api.YogBus.on(\"charge:overloaded\", 0, Overloaded.class,",
        "dev.yog.api.YogBus.emit(\"charge:overloaded\", Overloaded.class, o)",
        "public record DoubleRequest(long x) {}",
        "dev.yog.api.YogBus.provide(\"charge:double\", SampleScript.DoubleRequest.class,",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
    assert!(
        class.mods.iter().any(|m| m == "p.SampleScript$$Load"),
        "{:?}",
        class.mods
    );
}

/// A local a lambda captures and something changes: a cell.
#[test]
fn a_changed_capture_is_a_cell() {
    let src = "i32 F() {\n    let mut n = 0;\n    Action add = () => { n += 1; };\n    add();\n    return n;\n}\n";
    let out = java(src).unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "final dev.yog.script.Ref<Integer> n = new dev.yog.script.Ref<>(0);",
        "n.value += 1;",
        "return n.value;",
    ] {
        assert!(out.contains(want), "missing `{want}` in:\n{out}");
    }
}

/// A command: its methods' class, a way of running per how many arguments
/// it's given, declared when the mods load.
#[test]
fn commands_are_ways_of_running() {
    let src = "command \"charge\" {\n    server string Fill(Sender source, i32 amount = 1) requires !source.IsConsole => \"filled \" + amount;\n}\n";
    let checked = yog_script_analyze::check("Sample.ys", src);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let class = yog_script_java::compile("Sample.ys", src, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"));
    for want in [
        "public static final class ChargeCommand {",
        "static boolean $runFill0(dev.yog.script.yog.Sender source, java.util.List<String> $t",
        "int amount = 1;",
        "int amount = Integer.parseInt(",
        "if (!((!source.IsConsole()))) return false;",
        "source.Reply(Fill(source, amount));",
        "dev.yog.script.yog.Commands.declare(\"charge\", \"fill\", new String[] {  }, ChargeCommand::$runFill0);",
        "dev.yog.script.yog.Commands.declare(\"charge\", \"fill\", new String[] { \"int\" }, ChargeCommand::$runFill1);",
    ] {
        assert!(
            class.source.contains(want),
            "missing `{want}` in:\n{}",
            class.source
        );
    }
}

/// `Text.Of("key")` is Yog's `Text` of the key; its arguments go in
/// `With`; a `string` becomes one by `Text`'s implicit conversion.
#[test]
fn texts_are_yogs_text() {
    let src = "Text Full(i32 n) => Text.Of(\"m.full\").With(n);\nText Words() => \"plain\";\nstring Resolved() => Text.Plain(\"plain\").Resolve();\n";
    let checked = yog_script_analyze::check("T.ys", src);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", src, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for want in [
        "dev.yog.script.yog.Text.Of(\"m.full\").With(new Object[] { n })",
        "dev.yog.script.yog.Text.op_Implicit(\"plain\")",
        "dev.yog.script.yog.Text.Plain(\"plain\").Resolve()",
    ] {
        assert!(java.contains(want), "missing `{want}` in:\n{java}");
    }
}

/// A `params` parameter's arguments packed in an array of its item type;
/// an array given for it passed as it is.
#[test]
fn params_are_packed() {
    let src = "i32 Count(string f, params object[] xs) => xs.Length;\n\
               i32 A() => Count(\"x\", 1, \"two\");\ni32 B() => Count(\"x\");\ni32 C(object[] all) => Count(\"x\", move all);\n";
    let checked = yog_script_analyze::check("P.ys", src);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("P.ys", src, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for want in [
        "Count(\"x\", new Object[] { 1, \"two\" })",
        "Count(\"x\", new Object[] {  })",
        "Count(\"x\", all)",
    ] {
        assert!(java.contains(want), "missing `{want}` in:\n{java}");
    }
}

#[test]
fn item_text_provider_uses_the_typed_item_registration() {
    let source = r#"
mod TooltipRegistration {
    TooltipRegistration() {
        ItemObject.RegisterText("probe:item", Describe);
    }
    static ItemText? Describe(string snbt) => new ItemText(snbt, new string[] {"line"});
}
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    assert!(
        java.contains("dev.yog.script.yog.ItemObject.RegisterText("),
        "{java}"
    );
    assert!(java.contains("new dev.yog.script.yog.ItemText("), "{java}");
    assert!(java.contains("implements dev.yog.script.YsMod"), "{java}");
}

#[test]
fn rust_export_imports_preserve_scalar_signedness_and_arity() {
    let source = r#"
using Yog.Native;
[Import("probe:zero")] static extern u64 Zero();
[Import("probe:one")] static extern u64 One(u64 value);
[Import("probe:many")] static extern i64 Many(u32 a, i64 b, string c);
[Import("probe:clear")] static extern void Clear();
[Service("probe:service")] static extern i32 ServiceCall(i32 value);
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for want in [
        "YogExportCalls.call(\"probe:zero\", new dev.yog.api.YogExportScalar[] {  }",
        "YogExportCalls.call(\"probe:one\", new dev.yog.api.YogExportScalar[] { dev.yog.api.YogExportScalar.U64 }",
        "YogExportScalar.U32, dev.yog.api.YogExportScalar.I64, dev.yog.api.YogExportScalar.STRING",
        "YogExportScalar.UNIT, Void.class",
        "YogBus.call(\"probe:service\", new ServiceCallRequest(value)",
    ] {
        assert!(java.contains(want), "missing {want} in {java}");
    }
    assert!(!java.contains("OneRequest"), "{java}");
}

#[test]
fn rust_export_records_keep_field_widths_and_nullable_shapes() {
    let source = r#"
using Yog.Native;
record Port(string Label, u64 Direction);
record Model(u32 Count, Port[] Ports, string[] Labels, i16? Code);
[Import("probe:record")] static extern Model? Read(Model value);
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for want in [
        "new dev.yog.api.YogExportType[]",
        "YogExportRecord(Model.class, dev.yog.api.YogExportScalar.U32",
        "YogExportArray(Port.class, new dev.yog.api.YogExportRecord(Port.class",
        "YogExportArray(String.class, dev.yog.api.YogExportScalar.STRING)",
        "YogExportOptional(dev.yog.api.YogExportScalar.I16)",
        "YogExportOptional(new dev.yog.api.YogExportRecord(Model.class",
    ] {
        assert!(java.contains(want), "missing {want}: {java}");
    }
}

#[test]
fn rust_export_result_uses_typed_tagged_reply() {
    let source = r#"
using Yog.Native;
[Import("probe:level")] static extern Result<u8, string> Level(string dim, i32 x, u8 channel);
[Import("probe:emit")] static extern Result<Void, string> Emit(u8 value);
[Import("probe:echo")] static extern Result<u64, f64> Echo(Result<u64, f64> value);
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for want in [
        "YogExportResult<>(dev.yog.api.YogExportScalar.U8, Integer.class",
        "YogExportResult<>(dev.yog.api.YogExportScalar.UNIT, Void.class",
        "YogExportResult<>(dev.yog.api.YogExportScalar.U64, Long.class",
    ] {
        assert!(java.contains(want), "missing {want}: {java}");
    }
    assert!(!java.contains(">.class"), "{java}");
}

#[test]
fn rust_export_arrays_use_exact_primitive_carriers() {
    let source = r#"
using Yog.Native;
[Import("probe:numeric")] static extern u64[] Read(u64[] value);
[Import("probe:narrow")] static extern i8[] Narrow(u16[] value);
[Import("probe:float")] static extern f32[] Float(f64[] value);
[Import("probe:bool")] static extern bool[] Bool(bool[] value);
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for (class, kind) in [
        ("long", "U64"),
        ("byte", "I8"),
        ("int", "U16"),
        ("float", "F32"),
        ("double", "F64"),
        ("boolean", "BOOL"),
    ] {
        let want = format!("YogExportArray({class}.class, dev.yog.api.YogExportScalar.{kind})");
        assert!(java.contains(&want), "missing {want}: {java}");
    }
}

#[test]
fn an_import_does_not_silently_erase_unsupported_types() {
    for source in [
        r#"using Yog.Native;
record Model(i32 X) { public string Extra = "x"; }
[Import("probe:record")] static extern Model Read(Model value);"#,
        r#"using Yog.Native;
record Model(i32 X);
[Import("probe:result")] static extern Result<Model, string> Read();"#,
        r#"using Yog.Native;
[Import("probe:maybe")] static extern Result<u8, string>? Read();"#,
    ] {
        let checked = yog_script_analyze::check("T.ys", source);
        assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
        let errors = match yog_script_java::compile("T.ys", source, &checked, "p") {
            Ok(_) => panic!("unsupported import compiled"),
            Err(errors) => errors,
        };
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("unsupported Rust export")),
            "{errors:#?}"
        );
    }
}

#[test]
fn a_rust_import_cannot_also_claim_a_framed_service_address() {
    let source = r#"using Yog.Native;
[Import("probe:rust")] [Service("probe:service")]
static extern i32 Read(i32 value);"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(
        checked
            .problems
            .iter()
            .any(|p| p.message.contains("exactly one")),
        "{:#?}",
        checked.problems
    );
}

#[test]
fn try_import_requires_nullable_result_and_keeps_wire_option_distinct() {
    let source = r#"
using Yog.Native;
[TryImport("probe:maybe")] static extern Result<u8, string>? Read(u8 channel);
[Import("probe:wire")] static extern i32? Wire(i32 value);
static u8 Level(u8 channel, u8 fallback) {
    let result = Read(channel);
    if (result == null) { return 0; }
    return result.UnwrapOr(fallback);
}
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    assert!(java.contains("YogExportCalls.tryCall"), "{java}");
    assert!(
        java.contains("YogExportCalls.call") && java.contains("YogExportOptional"),
        "{java}"
    );
    assert!(
        java.contains("YogExportResult<>")
            && !java.contains("YogExportOptional(new dev.yog.api.YogExportResult"),
        "{java}"
    );
    for invalid in [
        r#"using Yog.Native; [TryImport("probe:bad")] static extern i32? Bad();"#,
        r#"using Yog.Native; [TryImport("probe:bad")] static extern Result<u8, string> Bad();"#,
        r#"using Yog.Native; [TryImport("probe:bad")] [Import("probe:bad")] static extern Result<u8, string>? Bad();"#,
        r#"using Yog.Native; [TryImport("probe:bad")] static Result<u8, string>? Bad() => null;"#,
        r#"public sealed class TryImport(string address) : Attribute {}
[TryImport("probe:bad")] static extern Result<u8, string>? Bad();"#,
    ] {
        let checked = yog_script_analyze::check("T.ys", invalid);
        assert!(checked.problems.iter().any(|p| p.is_error()), "{invalid}");
    }
}

#[test]
fn rust_export_collections_use_a_recursive_typed_contract() {
    let source = r#"
using Yog.Native;
using System.Collections.Generic;
[Import("probe:map")] static extern Result<Dictionary<string, List<u64?>>, string> Read(in Dictionary<string, List<u64?>> values);
[TryImport("probe:nullable")] static extern Result<List<Dictionary<string, u16>?>?, string>? Maybe();
[Import("probe:list")] static extern List<u8> Direct(in List<u8> values);
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for want in [
        "YogExportValue.map(dev.yog.api.YogExportValue.list(dev.yog.api.YogExportValue.optional(dev.yog.api.YogExportValue.scalar(dev.yog.api.YogExportScalar.U64, Long.class))))",
        "YogExportValue.list(dev.yog.api.YogExportValue.optional(dev.yog.api.YogExportValue.map(dev.yog.api.YogExportValue.scalar(dev.yog.api.YogExportScalar.U16, Integer.class))))",
        "YogExportResult.of(",
        "YogExportCalls.tryCall(",
        "YogExportCalls.callValue(",
    ] {
        assert!(java.contains(want), "missing {want}: {java}");
    }
    assert!(!java.contains(">.class"), "{java}");
}

#[test]
fn services_share_recursive_typed_native_layouts() {
    let source = r#"
using Yog.Native;
using System.Collections.Generic;
record Entry(u32 Color, u64 Count, string? Note);
record Snapshot(Entry[] Entries, List<Entry> Rows, string[] Labels);
[Service("probe:snapshot")] static extern Snapshot Read(Snapshot value);
[Service("probe:rows")] static extern List<Entry> Rows(List<Entry> value);
[Service("probe:answer")] static extern Result<u64, string> Answer(u64 value);
[Provide("probe:provide")] static Snapshot Echo(Snapshot value) => value;
"#;
    let checked = yog_script_analyze::check("T.ys", source);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let java = yog_script_java::compile("T.ys", source, &checked, "p")
        .unwrap_or_else(|p| panic!("{p:#?}"))
        .source;
    for want in [
        "YogExportRecord(Snapshot.class",
        "YogExportArray(Entry.class, new dev.yog.api.YogExportRecord(Entry.class",
        "YogExportValue.list(dev.yog.api.YogExportValue.positional(Entry.class",
        "YogExportDecoder<",
        "ReadRequest$Wire, ReadRequest$Reply",
        "RowsRequest$Wire, RowsRequest$Reply",
        "AnswerRequest$Wire, AnswerRequest$Reply",
        "EchoRequest$Wire",
        "EchoRequest$Reply",
    ] {
        assert!(java.contains(want), "missing {want}: {java}");
    }
    assert!(!java.contains(">.class"), "{java}");
}
