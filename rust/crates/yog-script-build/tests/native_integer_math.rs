//! Exact checked integer Math calls and allocation-free saturating conversions.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class IntegerMath {
    private i32 _effects = 0;
    public i32 Effects => _effects;
    private f32 Touch(f32 value) { _effects += 1; return value; }
    public readonly i32 Min(i32 a, i32 b) => Math.Min(a, b);
    public readonly i32 Max(i32 a, i32 b) => Math.Max(a, b);
    public readonly i64 WideMin(i64 a, i64 b) => Math.Min(a, b);
    public readonly i64 WideMax(i64 a, i64 b) => Math.Max(a, b);
    public readonly i32 Abs(i32 a) => Math.Abs(a);
    public readonly i64 WideAbs(i64 a) => Math.Abs(a);
    public readonly i32 Sign(i32 a) => Math.Sign(a);
    public readonly i32 WideSign(i64 a) => Math.Sign(a);
    public readonly i32 Clamp(i32 value, i32 low, i32 high) => Math.Clamp(value, low, high);
    public readonly i64 WideClamp(i64 value, i64 low, i64 high) => Math.Clamp(value, low, high);
    public readonly i32 Byte(f32 value) => Math.Clamp((i32)value, 0, 255);
    public readonly i32 Word(f32 value) => Math.Clamp((i32)value, 0, 65535);
    public i32 ByteOnce(f32 value) => Math.Clamp((i32)Touch(value), 0, 255);
    public readonly i32 Noncanonical(f32 value) => Math.Clamp((i32)value, -1, 255);
}
"#;

#[test]
fn native_math_uses_checked_clamp_and_saturating_casts() {
    let generated = lower("IntegerMath.ys", SOURCE).unwrap().code;
    assert!(generated.contains("as u8) as i32"), "{generated}");
    assert!(generated.contains("as u16) as i32"), "{generated}");
    assert!(generated.contains("wrapping_abs"));
    let directory =
        std::env::temp_dir().join(format!("yog-native-integer-math-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("main.rs");
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        format!(
            "{generated}\n{}",
            include_str!("fixtures/native_classes/integer-math-driver.rs.txt")
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for options in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(options)
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(&executable).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn jvm_integer_math_matches_native_contract() {
    let Some(result) = support::run(
        &[("IntegerMath.ys", SOURCE)],
        include_str!("fixtures/native_classes/integer-math-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
