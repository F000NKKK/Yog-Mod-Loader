//! Exact-width narrow values through checked authored methods and arrays.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class NarrowPrimitives {
    public static i8 SignedByte(i32 value) => (i8)value;
    public static i16 SignedWord(i32 value) => (i16)value;
    public static u16 UnsignedWord(i32 value) => (u16)value;
    public static i32 WidenByte(i8 value) => (i32)value;
    public static i32 WidenWord(i16 value) => (i32)value;
    public static i32 WidenUnsigned(u16 value) => (i32)value;
    public static u64 WidenUnsigned64(u16 value) => (u64)value;
}
"#;

#[test]
fn narrow_scalars_compile_and_run_with_exact_native_widths() {
    let generated = lower("NarrowPrimitives.ys", SOURCE)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let work = std::env::temp_dir().join(format!("yog-narrow-primitives-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(&input, format!(r#"{generated}
fn main() {{
    for value in -32768i32..=65535 {{
        assert_eq!(YsNarrowPrimitives::ys_WidenByte(YsNarrowPrimitives::ys_SignedByte(value)), (value as i8) as i32);
        assert_eq!(YsNarrowPrimitives::ys_WidenWord(YsNarrowPrimitives::ys_SignedWord(value)), (value as i16) as i32);
        assert_eq!(YsNarrowPrimitives::ys_WidenUnsigned(YsNarrowPrimitives::ys_UnsignedWord(value)), (value as u16) as i32);
        assert_eq!(YsNarrowPrimitives::ys_WidenUnsigned64(YsNarrowPrimitives::ys_UnsignedWord(value)), u64::from(value as u16));
    }}
}}"#)).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn narrow_scalars_match_the_real_jvm() {
    let Some(result) = support::run(
        &[("NarrowPrimitives.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        for(int value=-32768; value<=65535; value++) {
            if (t.NarrowPrimitivesScript.NarrowPrimitives.WidenByte(t.NarrowPrimitivesScript.NarrowPrimitives.SignedByte(value)) != (byte)value) return "byte";
            if (t.NarrowPrimitivesScript.NarrowPrimitives.WidenWord(t.NarrowPrimitivesScript.NarrowPrimitives.SignedWord(value)) != (short)value) return "word";
            if (t.NarrowPrimitivesScript.NarrowPrimitives.WidenUnsigned(t.NarrowPrimitivesScript.NarrowPrimitives.UnsignedWord(value)) != (value & 65535)) return "unsigned";
            if (t.NarrowPrimitivesScript.NarrowPrimitives.WidenUnsigned64(t.NarrowPrimitivesScript.NarrowPrimitives.UnsignedWord(value)) != (value & 65535L)) return "unsigned64";
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const ARRAYS: &str = r#"
public sealed class NarrowValues {
    public static i8? ByteOrNone(bool present, i8 value) {
        if (!present) { return null; }
        return value;
    }
    public static i16? WordOrNone(bool present, i16 value) {
        if (!present) { return null; }
        return value;
    }
    public static u16? UnsignedOrNone(bool present, u16 value) {
        if (!present) { return null; }
        return value;
    }
    public static i32 ReadByte(in i8[] values, i32 index) => (i32)values[index];
    public static i32 ReadWord(in i16[] values, i32 index) => (i32)values[index];
    public static i32 ReadUnsigned(in u16[] values, i32 index) => (i32)values[index];
}
"#;

#[test]
fn narrow_arrays_and_optional_returns_keep_carriers() {
    let generated = lower("NarrowValues.ys", ARRAYS)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let work = std::env::temp_dir().join(format!("yog-narrow-array-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{generated}
fn main() {{
    let a = [i8::MIN, i8::MAX]; let b = [i16::MIN, i16::MAX]; let c = [0u16, u16::MAX];
    assert_eq!(YsNarrowValues::ys_ReadByte(&a, 0), -128);
    assert_eq!(YsNarrowValues::ys_ReadWord(&b, 0), -32768);
    assert_eq!(YsNarrowValues::ys_ReadUnsigned(&c, 1), 65535);
    assert_eq!(YsNarrowValues::ys_ByteOrNone(true, a[0]), Some(-128));
    assert_eq!(YsNarrowValues::ys_WordOrNone(true, b[0]), Some(-32768));
    assert_eq!(YsNarrowValues::ys_UnsignedOrNone(true, c[1]), Some(65535));
    assert_eq!(YsNarrowValues::ys_ByteOrNone(false, a[1]), None);
    assert_eq!(YsNarrowValues::ys_WordOrNone(false, b[1]), None);
    assert_eq!(YsNarrowValues::ys_UnsignedOrNone(false, c[0]), None);
}}"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn narrow_arrays_and_optional_returns_match_jvm() {
    let Some(result) = support::run(
        &[("NarrowValues.ys", ARRAYS)],
        r#"((java.util.function.Supplier<String>) () -> {
        byte[] bytes = {Byte.MIN_VALUE, Byte.MAX_VALUE};
        short[] b = {Short.MIN_VALUE, Short.MAX_VALUE};
        int[] c = {0, 65535};
        if(t.NarrowValuesScript.NarrowValues.ReadByte(bytes, 0) != -128) return "byte array";
        if(t.NarrowValuesScript.NarrowValues.ReadWord(b, 0) != -32768) return "word array";
        if(t.NarrowValuesScript.NarrowValues.ReadUnsigned(c, 1) != 65535) return "unsigned array";
        if(t.NarrowValuesScript.NarrowValues.ByteOrNone(true, bytes[0]) != -128) return "byte present";
        if(t.NarrowValuesScript.NarrowValues.WordOrNone(true, b[0]) != -32768) return "word present";
        if(t.NarrowValuesScript.NarrowValues.UnsignedOrNone(true, c[1]) != 65535) return "unsigned present";
        if(t.NarrowValuesScript.NarrowValues.ByteOrNone(false, bytes[1]) != null) return "byte absent";
        if(t.NarrowValuesScript.NarrowValues.WordOrNone(false, b[1]) != null) return "word absent";
        if(t.NarrowValuesScript.NarrowValues.UnsignedOrNone(false, c[0]) != null) return "unsigned absent";
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn allocated_numeric_arrays_use_exact_zero_carriers() {
    // All supported numeric scalar carriers, tested through runtime allocation
    // and not just through borrowed slices prepared by a host.
    let types = [
        "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool",
    ];
    let methods = types
        .iter()
        .map(|ty| format!("public static {ty}[] Make{ty}(i32 len) => new {ty}[len];"))
        .collect::<Vec<_>>()
        .join("\n");
    let source = format!("public sealed class Allocated {{ {methods} }}");
    let generated = lower("Allocated.ys", &source).unwrap().code;
    let work = std::env::temp_dir().join(format!("yog-allocated-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    let checks = types.iter().map(|ty| {
        let zero = match *ty { "bool" => "false".to_owned(), "f32"|"f64" => format!("0.0{ty}"), _ => format!("0{ty}") };
        format!("assert_eq!(YsAllocated::ys_Make{ty}(5), vec![{zero};5]);assert!(YsAllocated::ys_Make{ty}(0).is_empty());")
    }).collect::<Vec<_>>().join("\n");
    fs::write(&input, format!("{generated}\nfn main() {{ {checks} }}")).unwrap();
    for flags in [&[][..], &["-O"][..]] {
        let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
    let checks = types.iter().map(|ty| {
        let zero=if *ty=="bool" {"false"} else {"0"};
        format!("var v{ty}=t.AllocatedScript.Allocated.Make{ty}(5);if(v{ty}.length!=5 || t.AllocatedScript.Allocated.Make{ty}(0).length!=0) return \"length-{ty}\"; for(var value:v{ty}) if(value!={zero})return \"zero-{ty}\";")
    }).collect::<Vec<_>>().join("\n");
    let driver = format!(
        "((java.util.function.Supplier<String>) () -> {{ {checks} return \"PASS\"; }}).get()"
    );
    let Some(result) = support::run(&[("Allocated.ys", &source)], &driver) else {
        return;
    };
    assert_eq!(result, "PASS");
}
