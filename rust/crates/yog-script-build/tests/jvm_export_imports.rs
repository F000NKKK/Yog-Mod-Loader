//! Native-export imports are real Java methods emitted from YS.
mod support;

#[test]
fn export_import_signature_compiles_on_the_actual_jvm_api() {
    let source = r#"
using Yog.Native;
[Import("probe:zero")] public static extern u64 Zero();
[Import("probe:one")] public static extern u64 One(u64 value);
[Import("probe:many")] public static extern bool Many(u8 a, u16 b, u32 c, u64 d);
[Import("probe:unit")] public static extern void Unit(i32 value);
[Service("probe:framed")] public static extern i32 Framed(i32 value);
[Import("probe:metadata")] public static extern Metadata? MetadataCall(Metadata value);

"#;
    let Some(value) = support::run(
        &[
            ("Imports.ys", source),
            (
                "Port.ys",
                "public record Port(string Label, u64 Direction);",
            ),
            (
                "Metadata.ys",
                "public record Metadata(u32 Count, Port[] Ports, string[] Labels, i16? Code);",
            ),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var type = t.ImportsScript.class;
                if (type.getMethod("Zero").getReturnType() != long.class) return "zero";
                if (type.getMethod("One", long.class).getReturnType() != long.class) return "one";
                if (type.getMethod("Many", int.class, int.class, long.class, long.class).getReturnType() != boolean.class) return "many";
                if (type.getMethod("Unit", int.class).getReturnType() != void.class) return "unit";
                if (type.getMethod("Framed", int.class).getReturnType() != int.class) return "framed";
                if (type.getMethod("MetadataCall", t.MetadataScript.Metadata.class).getReturnType() != t.MetadataScript.Metadata.class) return "metadata";
                return "PASS";
            } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}

#[test]
fn scalar_result_imports_compile_to_typed_jvm_methods() {
    let source = r#"
using Yog.Native;
[Import("probe:level")] static extern Result<u8, string> Level(string capability, Position pos, u8 channel);
[Import("probe:emit")] static extern Result<Void, string> Emit(Position pos, u8 value);
[Import("probe:echo")] static extern Result<u64, f64> Echo(Result<u64, f64> value);
[Import("probe:optional")] static extern Result<u8?, string?> EchoOptional(Result<u8?, string?> value);
"#;
    let Some(value) = support::run(
        &[
            ("Imports.ys", source),
            (
                "Position.ys",
                "public record Position(string Dim, i32 X, i32 Y, i32 Z);",
            ),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var type = t.ImportsScript.class;
                var level = type.getMethod("Level", String.class, t.PositionScript.Position.class, int.class);
                var emit = type.getMethod("Emit", t.PositionScript.Position.class, int.class);
                var echo = type.getMethod("Echo", dev.yog.script.Result.class);
                var optional = type.getMethod("EchoOptional", dev.yog.script.Result.class);
                if (!optional.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<java.lang.Integer, java.lang.String>")) return optional.toString();
                if (!level.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<java.lang.Integer, java.lang.String>")) return level.toString();
                if (!emit.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<java.lang.Void, java.lang.String>")) return emit.toString();
                if (!echo.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<java.lang.Long, java.lang.Double>")) return echo.toString();
                return "PASS";
            } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}

#[test]
fn optional_result_imports_keep_typed_jvm_signatures_and_checked_null_flow() {
    let source = r#"
using Yog.Native;
[TryImport("probe:level")] static extern Result<u8, string>? Level(string capability, Position pos, u8 channel);
[TryImport("probe:emit")] static extern Result<Void, string>? Emit(Position pos, u8 value);
static u8 TryRead(string dim, u8 channel, u8 fallback) {
    let result = Level("redstone", new Position(dim, 1, 2, 3), channel);
    if (result == null) { return 0; }
    return result.UnwrapOr(fallback);
}
static void Discard(string dim, u8 value) {
    Emit(new Position(dim, 1, 2, 3), value);
}
"#;
    let Some(value) = support::run(
        &[
            ("Imports.ys", source),
            (
                "Position.ys",
                "public record Position(string Dim, i32 X, i32 Y, i32 Z);",
            ),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var type = t.ImportsScript.class;
                var level = type.getMethod("Level", String.class, t.PositionScript.Position.class, int.class);
                var emit = type.getMethod("Emit", t.PositionScript.Position.class, int.class);
                if (!level.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<java.lang.Integer, java.lang.String>")) return level.toString();
                if (!emit.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<java.lang.Void, java.lang.String>")) return emit.toString();
                if (type.getMethod("Discard", String.class, int.class).getReturnType() != void.class) return "discard";
                return "PASS";
            } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}

#[test]
fn result_error_or_null_uses_actual_generic_jvm_result() {
    let source = r#"
static string? Text(Result<u8, string> result) => result.ErrorOrNull();
static i32? Number(Result<Void, i32> result) => result.ErrorOrNull();
"#;
    let Some(value) = support::run(
        &[("Imports.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            if (t.ImportsScript.Text(new dev.yog.script.Result.Ok<Integer, String>(0)) != null) return "success";
            if (!"@нет сети🌍".equals(t.ImportsScript.Text(new dev.yog.script.Result.Err<Integer, String>("@нет сети🌍")))) return "unicode";
            if (!"".equals(t.ImportsScript.Text(new dev.yog.script.Result.Err<Integer, String>("")))) return "empty";
            if (t.ImportsScript.Text(new dev.yog.script.Result.Err<Integer, String>(null)) != null) return "nullable error";
            if (t.ImportsScript.Number(new dev.yog.script.Result.Ok<Void, Integer>(null)) != null) return "unit";
            if (!Integer.valueOf(0).equals(t.ImportsScript.Number(new dev.yog.script.Result.Err<Void, Integer>(0)))) return "zero error";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}

#[test]
fn recursive_collection_imports_compile_to_real_jvm_methods() {
    let source = r#"
using Yog.Native;
using System.Collections.Generic;
[Import("probe:map")] static extern Result<Dictionary<string, List<u64?>>, string> Read(in Dictionary<string, List<u64?>> values);
[TryImport("probe:maybe")] static extern Result<List<Dictionary<string, u16>?>?, string>? Maybe();
[Import("probe:direct")] static extern List<u8> Direct(in List<u8> values);
"#;
    let Some(value) = support::run(
        &[("Imports.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var type = t.ImportsScript.class;
                var read = type.getMethod("Read", dev.yog.script.collections.generic.Dictionary.class);
                var maybe = type.getMethod("Maybe");
                var direct = type.getMethod("Direct", dev.yog.script.collections.generic.List.class);
                if (!read.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<dev.yog.script.collections.generic.Dictionary<java.lang.String, dev.yog.script.collections.generic.List<java.lang.Long>>, java.lang.String>")) return read.toString();
                if (!maybe.getGenericReturnType().getTypeName().equals("dev.yog.script.Result<dev.yog.script.collections.generic.List<dev.yog.script.collections.generic.Dictionary<java.lang.String, java.lang.Integer>>, java.lang.String>")) return maybe.toString();
                if (!direct.getGenericReturnType().getTypeName().equals("dev.yog.script.collections.generic.List<java.lang.Integer>")) return direct.toString();
                return "PASS";
            } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}

/// Authored records and their ordinary collections use the exact same
/// positional service frames as Rust Schema, including unsigned widths.
#[test]
fn authored_service_records_and_collections_match_rust_schema() {
    use substrate_data::Schema;
    #[derive(Schema)]
    struct Entry {
        color: u32,
        count: u64,
        note: Option<String>,
    }
    #[derive(Schema)]
    struct Snapshot {
        entries: Vec<Entry>,
        rows: Vec<Entry>,
        labels: Vec<String>,
    }
    let source = r#"
using Yog.Native;
using System.Collections.Generic;
public record Entry(u32 Color, u64 Count, string? Note);
public record Snapshot(Entry[] Entries, List<Entry> Rows, string[] Labels);
[Service("probe:snapshot")] public static extern Snapshot Read(Snapshot value);
[Service("probe:rows")] public static extern List<Entry> Rows(List<Entry> value);
[Service("probe:answer")] public static extern Result<u64, string> Answer(u64 value);
[Provide("probe:provide")] public static Snapshot Echo(Snapshot value) => value;
"#;
    let Some(value) = support::run(
        &[("Service.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            try {
                var first = new t.ServiceScript.Entry(0xFFFFFFFFL, -1L, null);
                var second = new t.ServiceScript.Entry(0x80000000L, Long.MIN_VALUE, "Yog");
                var rows = new dev.yog.script.collections.generic.List<t.ServiceScript.Entry>();
                rows.Add(second); rows.Add(first);
                var snapshot = new t.ServiceScript.Snapshot(new t.ServiceScript.Entry[]{first,second}, rows, new String[]{"", "Yog"});
                var type = t.ServiceScript.class;
                var field = type.getDeclaredField("ReadRequest$Reply");
                field.setAccessible(true);
                var codec = (dev.yog.api.YogExportType) field.get(null);
                var out = dev.yog.data.YogFrame.Packer.take();
                codec.pack(out, snapshot);
                byte[] bytes = out.finish();
                out.release();
                var in = new dev.yog.data.YogFrame.Unpacker(bytes);
                var decoded = (t.ServiceScript.Snapshot) codec.unpack(in);
                in.finish();
                if (decoded.Entries().length != 2 || !decoded.Entries()[0].equals(first)
                    || !decoded.Rows().get(0).equals(second) || !decoded.Rows().get(1).equals(first)
                    || !java.util.Arrays.equals(decoded.Labels(), snapshot.Labels())) return "bad roundtrip";
                var generic = type.getDeclaredField("RowsRequest$Reply");
                generic.setAccessible(true);
                if (!(generic.get(null) instanceof dev.yog.api.YogExportDecoder<?>)) return "erased list";
                return java.util.HexFormat.of().formatHex(bytes);
            } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
        }).get()"#,
    ) else {
        return;
    };
    let a = || Entry {
        color: u32::MAX,
        count: u64::MAX,
        note: None,
    };
    let b = || Entry {
        color: 0x80000000,
        count: 0x8000000000000000,
        note: Some("Yog".into()),
    };
    let expected = substrate_data::frame::to_frame(&Snapshot {
        entries: vec![a(), b()],
        rows: vec![b(), a()],
        labels: vec![String::new(), "Yog".into()],
    });
    let hex: String = expected.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(value, hex);
}
