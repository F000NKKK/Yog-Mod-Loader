//! The native emitter must match JVM signed bit operations and masked counts.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::lower;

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
    public readonly bool Both(bool a, bool b) => a & b;
    public readonly bool Either(bool a, bool b) => a | b;
    public readonly bool Exclusive(bool a, bool b) => a ^ b;
}
"#;

#[test]
fn signed_bit_operations_match_masked_counts_in_debug_and_release() {
    let generated = lower("Bits.ys", SOURCE).unwrap().code;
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
        &[("Bits.ys", SOURCE)],
        include_str!("fixtures/native_classes/bits-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
