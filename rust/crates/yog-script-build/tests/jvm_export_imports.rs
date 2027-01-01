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
