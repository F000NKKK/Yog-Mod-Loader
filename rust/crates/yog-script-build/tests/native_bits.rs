//! The native emitter must match JVM signed bit operations and masked counts.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower, lower_project};

const SOURCE: &str = r#"
public sealed class Bits {
    private i32 _effects = 0;
    public i32 Effects => _effects;
    private bool Touch(bool value) { _effects += 1; return value; }
    public bool EagerAnd() => false & Touch(true);
    public bool EagerOr() => true | Touch(false);
    public bool EagerXor() => true ^ Touch(true);
    public readonly i32 And(i32 a, i32 b) => a & b;
    public readonly i32 Or(i32 a, i32 b) => a | b;
    public readonly i32 Xor(i32 a, i32 b) => a ^ b;
    public readonly i32 Not(i32 a) => ~a;
    public readonly i32 Left(i32 a, i32 n) => a << n;
    public readonly i32 Right(i32 a, i32 n) => a >> n;
    public readonly i64 WideAnd(i64 a, i64 b) => a & b;
    public readonly i64 WideOr(i64 a, i64 b) => a | b;
    public readonly i64 WideXor(i64 a, i64 b) => a ^ b;
    public readonly i64 WideNot(i64 a) => ~a;
    public readonly i64 WideLeft(i64 a, i32 n) => a << n;
    public readonly i64 WideRight(i64 a, i32 n) => a >> n;
    public readonly i64 Widen(i32 value) => (i64)value;
    public readonly i32 Narrow(i64 value) => (i32)value;
    public readonly i64 Mix(i64 hash, i32 value) => (hash ^ (i64)value) * 1099511628211i64;
    public readonly i64 Rotate(i64 value) => (value << 17) | ((value >> 47) & 131071i64);
    public readonly i64 WideMin() => -9223372036854775808i64;
    public readonly i64 WideMax() => 9223372036854775807i64;
    public readonly i32 NarrowMin() => -2147483648i32;
    public readonly i32 NarrowMax() => 2147483647i32;
    public readonly i64 Decimal() => 000_019i64;
    public readonly i32 Decimal32() => 000_019i32;
    public readonly i64 MixedAdd(i64 a, i32 b) => a + b;
    public readonly i64 MixedReverseAdd(i32 a, i64 b) => a + b;
    public readonly i64 MixedSub(i64 a, i32 b) => a - b;
    public readonly i64 MixedReverseSub(i32 a, i64 b) => a - b;
    public readonly i64 MixedMul(i64 a, i32 b) => a * b;
    public readonly i64 MixedDiv(i64 a, i32 b) => a / b;
    public readonly i64 MixedRem(i64 a, i32 b) => a % b;
    public readonly i64 MixedReverseDiv(i32 a, i64 b) => a / b;
    public readonly i64 MixedReverseRem(i32 a, i64 b) => a % b;
    public readonly i64 MixedAnd(i64 a, i32 b) => a & b;
    public readonly i64 MixedOr(i32 a, i64 b) => a | b;
    public readonly i64 MixedXor(i64 a, i32 b) => a ^ b;
    public readonly bool MixedEqual(i64 a, i32 b) => a == b;
    public readonly bool MixedUnequal(i32 a, i64 b) => a != b;
    public readonly bool MixedLess(i64 a, i32 b) => a < b;
    public readonly bool MixedLessEqual(i32 a, i64 b) => a <= b;
    public readonly bool MixedGreater(i64 a, i32 b) => a > b;
    public readonly bool MixedGreaterEqual(i32 a, i64 b) => a >= b;
    public readonly i64 InnerWrap(i32 a, i64 b) => (a + 1) + b;
    private i32 Mark32(i32 value) { _effects = _effects * 10 + 1; return value; }
    private i64 Mark64(i64 value) { _effects = _effects * 10 + 2; return value; }
    public i64 OrderedMixed(i32 a, i64 b) {
        _effects = 0;
        return Mark32(a) - Mark64(b);
    }
    public i64 OrderedWide(i64 a, i32 b) {
        _effects = 0;
        return Mark64(a) - Mark32(b);
    }
    public readonly bool Both(bool a, bool b) => a & b;
    public readonly bool Either(bool a, bool b) => a | b;
    public readonly bool Exclusive(bool a, bool b) => a ^ b;
}
"#;

const LAYOUT: &str = r#"
public record TransitionLayout(i32 MaskBits, i64 MaskCount) {
    public readonly bool ContainsMask(i64 mask) => mask >= 0 && mask < MaskCount;
    public readonly i64 Index(i64 state, i32 mask) => (state << MaskBits) + mask;
    public readonly i64 ReadShift(i64 state) => state >> MaskBits;
}
"#;

const FINGERPRINT: &str = r#"
public record Fingerprint(i64 Full) {
    public readonly Fingerprint Mix(i32 value) => new Fingerprint((Full ^ (i64)value) * 1099511628211i64);
    public readonly i64 Rotate() => (Full << 17) | ((Full >> 47) & 131071i64);
}
"#;

#[test]
fn signed_bit_operations_match_masked_counts_in_debug_and_release() {
    let generated = lower_project(&[
        NativeSource {
            name: "Bits.ys",
            text: SOURCE,
        },
        NativeSource {
            name: "Fingerprint.ys",
            text: FINGERPRINT,
        },
        NativeSource {
            name: "TransitionLayout.ys",
            text: LAYOUT,
        },
    ])
    .unwrap()
    .code;
    let directory = std::env::temp_dir().join(format!("yog-native-bits-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("main.rs");
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        format!(
            "{generated}\n{}",
            include_str!("fixtures/native_classes/bits-driver.rs.txt")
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
fn jvm_bit_operations_match_the_native_contract() {
    let Some(result) = support::run(
        &[
            ("Bits.ys", SOURCE),
            ("Fingerprint.ys", FINGERPRINT),
            ("TransitionLayout.ys", LAYOUT),
        ],
        include_str!("fixtures/native_classes/bits-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn invalid_signed_literals_and_checked_narrowing_are_refused() {
    for source in [
        "public sealed class C { public i64 F() => 9223372036854775808i64; }",
        "public sealed class C { public i32 F() => 2147483648i32; }",
        "public sealed class C { public i64 F() => 1.5i64; }",
        "public sealed class C { public i32 F(i64 x) { checked { return (i32)x; } } }",
        "public sealed class C { public i64 F(i64 x, i32 y) { checked { return x + y; } } }",
        "public sealed class C { public i64 F(i64 x, i64 n) => x << n; }",
        "public sealed class C { public f64 F(i64 x, f64 y) => x + y; }",
        "public sealed class C { public i32 F(i64 x, i32 y) => x + y; }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}
