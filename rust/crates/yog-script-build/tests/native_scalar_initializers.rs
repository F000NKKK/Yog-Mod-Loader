//! Typed numeric literals remain exact when constructing native owned classes.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower, lower_project};

const COUNTER: &str = r#"
public sealed class Counter {
    private u64 _value;
    public Counter(u64 value) { _value = value; }
    public u64 Value => _value;
}
"#;
const INITIAL: &str = r#"
public sealed class Initial {
    private u8 _byte = 255u8;
    private u32 _unsigned = 4294967295u32;
    private u64 _wide = 18446744073709551615u64;
    private i32 _signed = 2147483647i32;
    private i64 _long = 9223372036854775807i64;
    private f32 _float = 1.00000011920928955078125f32;
    private Counter _counter = new Counter(9223372036854775808u64);
    private u64 _assigned;
    private Counter _created;
    public Initial() {
        _assigned = 18446744073709551614u64;
        _created = new Counter(0u64);
    }
    public u8 ByteValue => _byte;
    public u32 Unsigned => _unsigned;
    public u64 Wide => _wide;
    public i32 Signed => _signed;
    public i64 LongValue => _long;
    public f32 FloatValue => _float;
    public u64 CounterValue => _counter.Value;
    public u64 Assigned => _assigned;
    public u64 Created => _created.Value;
}
"#;

#[test]
fn explicit_scalar_initializers_compile_and_preserve_full_width() {
    let code = lower_project(&[
        NativeSource {
            name: "Counter.ys",
            text: COUNTER,
        },
        NativeSource {
            name: "Initial.ys",
            text: INITIAL,
        },
    ])
    .unwrap()
    .code;
    let dir = std::env::temp_dir().join(format!("yog-native-scalar-init-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    fs::write(
        &source,
        format!(
            "{code}\n{}",
            r#"
fn main() {
    let value = YsInitial::new();
    assert_eq!(value.ys_ByteValue(), u8::MAX);
    assert_eq!(value.ys_Unsigned(), u32::MAX);
    assert_eq!(value.ys_Wide(), u64::MAX);
    assert_eq!(value.ys_Signed(), i32::MAX);
    assert_eq!(value.ys_LongValue(), i64::MAX);
    assert_eq!(value.ys_FloatValue().to_bits(), 0x3f800001);
    assert_eq!(value.ys_CounterValue(), 1u64 << 63);
    assert_eq!(value.ys_Assigned(), u64::MAX - 1);
    assert_eq!(value.ys_Created(), 0);
}
"#
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let build = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explicit_scalar_initializers_match_the_real_jvm() {
    let Some(result) = support::run(
        &[("Counter.ys", COUNTER), ("Initial.ys", INITIAL)],
        r#"
((java.util.function.Supplier<String>) () -> {
    var value = new t.InitialScript.Initial();
    if (value.ByteValue() != 255) return "byte";
    if (value.Unsigned() != 4294967295L) return "u32";
    if (value.Wide() != -1L) return "u64";
    if (value.Signed() != Integer.MAX_VALUE) return "i32";
    if (value.LongValue() != Long.MAX_VALUE) return "i64";
    if (Float.floatToRawIntBits(value.FloatValue()) != 0x3f800001) return "f32";
    if (value.CounterValue() != Long.MIN_VALUE) return "nested";
    if (value.Assigned() != -2L || value.Created() != 0L) return "ctor";
    return "PASS";
}).get()
"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn construction_still_rejects_overflow_units_and_receiver_dependencies() {
    for source in [
        "public sealed class Bad { private u64 _x = 18446744073709551616u64; public u64 X => _x; }",
        "public sealed class Bad { private u32 _x = 4294967296u32; public u32 X => _x; }",
        "public sealed class Bad { private u8 _x = 256u8; public u8 X => _x; }",
        "public sealed class Bad { private i32 _x = 2147483648i32; public i32 X => _x; }",
        "public sealed class Bad { private i64 _x = 9223372036854775808i64; public i64 X => _x; }",
        "public sealed class Bad { private f32 _x = 1e40f32; public f32 X => _x; }",
        "public sealed class Bad { private u64 _x = 1ticks; public u64 X => _x; }",
        "public sealed class Bad { private u64 _x = 1u32; public u64 X => _x; }",
        "public sealed class Bad { private u64 _x = Read(); public u64 X => _x; private static u64 Read() => 1u64; }",
        "public sealed class Bad { private u64 _a = 1u64; private u64 _x = _a; public u64 X => _x; }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
