use std::{fs, process::Command};
use yog_script_build::native::lower;

#[test]
fn unsigned_native_values_preserve_their_width() {
    let source = r#"
mod Widths {
    public static u32 Max32() => 4294967295u32;
    public static u64 Max64() => 18446744073709551615u64;
    public static u64 High64() => 9223372036854775808u64;
    public static u64 Identity(u64 value) { let same = value; return same; }
    public static bool Less(u64 a, u64 b) => a < b;
    public static bool AtMost(u64 a, u64 b) => a <= b;
    public static bool Greater(u64 a, u64 b) => a > b;
    public static bool AtLeast(u64 a, u64 b) => a >= b;
    public static bool Equal(u64 a, u64 b) => a == b;
    public static bool Less32(u32 a, u32 b) => a < b;
    public static u64 Add(u64 a, u64 b) => a + b;
    public static u64 Subtract(u64 a, u64 b) => a - b;
    public static u64 Multiply(u64 a, u64 b) => a * b;
    public static u64 Divide(u64 a, u64 b) => a / b;
    public static u64 Remainder(u64 a, u64 b) => a % b;
}
"#;
    let generated = lower("Widths.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.providers().is_empty());
    assert!(generated.code.contains("18446744073709551615u64"));
    assert!(generated.code.contains("4294967295u32"));
    assert!(generated.code.contains("9223372036854775808u64"));
    execute_widths(&generated.code);
}

fn execute_widths(code: &str) {
    let dir = std::env::temp_dir().join(format!("yog-unsigned-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("widths.rs");
    let lib = dir.join("libwidths.rlib");
    let caller = dir.join("caller.rs");
    let exe = dir.join(format!("caller{}", std::env::consts::EXE_SUFFIX));
    fs::write(&source, code).unwrap();
    fs::write(
        &caller,
        r#"
use widths::*;
fn main() {
    assert_eq!(ys_Max32(), u32::MAX);
    assert_eq!(ys_Max64(), u64::MAX);
    assert_eq!(ys_High64(), 1u64 << 63);
    let values = [0u64, 1, i64::MAX as u64, 1u64 << 63, u64::MAX - 1, u64::MAX];
    for a in values {
        assert_eq!(ys_Identity(a), a);
        for b in values {
            assert_eq!(ys_Less(a, b), a < b);
            assert_eq!(ys_AtMost(a, b), a <= b);
            assert_eq!(ys_Greater(a, b), a > b);
            assert_eq!(ys_AtLeast(a, b), a >= b);
            assert_eq!(ys_Equal(a, b), a == b);
            assert_eq!(ys_Add(a, b), a.wrapping_add(b));
            assert_eq!(ys_Subtract(a, b), a.wrapping_sub(b));
            assert_eq!(ys_Multiply(a, b), a.wrapping_mul(b));
            if b != 0 {
                assert_eq!(ys_Divide(a,b), a/b);
                assert_eq!(ys_Remainder(a,b), a%b);
            }
        }
    }
    let counts = [0u32, 1, i32::MAX as u32, 1u32 << 31, u32::MAX];
    for a in counts {
        for b in counts {
            assert_eq!(ys_Less32(a, b), a < b);
        }
    }
}
"#,
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "--crate-type=rlib",
                "--crate-name=widths",
            ])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&lib)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings", "--extern"])
            .arg(format!("widths={}", lib.display()))
            .args(flags)
            .arg(&caller)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unsigned_local_storage_does_not_change_the_provider_wire_or_admit_unproven_arithmetic() {
    for source in [
        "mod M { [Provide(\"m:bad\")] public static u64 Bad(u64 x) => x; }",
        "mod M { public static u64 Bad(u64 x, u64 y) { let mut n = x; n /= y; return n; } }",
        "mod M { public static u64 Bad(u64 x, u64 y) { let mut n = x; n %= y; return n; } }",
        "mod M { public static u64 Bad(u64 x, u64 y) => checked(x + y); }",
        "mod M { public static u32 Bad(u32 x, u32 y) => x + y; }",
        "mod M { public static u32 Bad(u32 x, u32 y) => x / y; }",
        "mod M { public static u64 Bad() => 18446744073709551616u64; }",
        "mod M { public static u32 Bad() => 4294967296u32; }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
