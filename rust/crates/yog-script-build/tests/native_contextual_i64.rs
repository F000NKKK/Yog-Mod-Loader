//! Contextually typed signed literals must retain their intended width at both backends.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;
const SOURCE: &str = r#"public sealed class ContextualI64 {
    public static i64 Sentinel() => -1;
    public static i64 Branch(bool present) { if (!present) { return -1; } return 5; }
    public static i64 Choose(bool present) => present ? 5 : -1;
    public static i64 Large() => -4294967295;
    public static i64 SignedMin32() => -2147483648;
    public static i64 ExplicitMin64() => -9223372036854775808i64;
    public static i64 Local() { let mut value: i64 = -1; let first = value; value = -2; return first + value; }
    private static i64 Echo(i64 value) => value;
    public static i64 Argument() => Echo(-3);
    public static i64 Nested() => -(-4294967295);
    public static i32 Ordinary(i32 value) => -value;
}"#;
#[test]
fn native_contextual_negative_i64_literals_compile_and_execute() {
    let generated = lower("ContextualI64.ys", SOURCE).unwrap_or_else(|e| panic!("{e:#?}"));
    let work = std::env::temp_dir().join(format!("yog-context-i64-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    fs::write(
        &source,
        format!(
            r#"{}
fn main() {{
    assert_eq!(YsContextualI64::ys_Sentinel(), -1);
    assert_eq!(YsContextualI64::ys_Branch(false), -1);
    assert_eq!(YsContextualI64::ys_Branch(true), 5);
    assert_eq!(YsContextualI64::ys_Choose(false), -1);
    assert_eq!(YsContextualI64::ys_Choose(true), 5);
    assert_eq!(YsContextualI64::ys_Large(), -4294967295);
    assert_eq!(YsContextualI64::ys_SignedMin32(), -2147483648);
    assert_eq!(YsContextualI64::ys_ExplicitMin64(), i64::MIN);
    assert_eq!(YsContextualI64::ys_Local(), -3);
    assert_eq!(YsContextualI64::ys_Argument(), -3);
    assert_eq!(YsContextualI64::ys_Nested(), 4294967295);
    assert_eq!(YsContextualI64::ys_Ordinary(i32::MIN), i32::MIN);
}}
"#,
            generated.code
        ),
    )
    .unwrap();
    let exe = work.join("probe");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for profile in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(profile)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            generated.code
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}
#[test]
fn jvm_contextual_negative_i64_literals_compile_and_execute() {
    let Some(result) = support::run(
        &[("ContextualI64.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
    if (t.ContextualI64Script.ContextualI64.Sentinel()!=-1L || t.ContextualI64Script.ContextualI64.Branch(false)!=-1L || t.ContextualI64Script.ContextualI64.Branch(true)!=5L || t.ContextualI64Script.ContextualI64.Choose(false)!=-1L || t.ContextualI64Script.ContextualI64.Choose(true)!=5L || t.ContextualI64Script.ContextualI64.Large()!=-4294967295L || t.ContextualI64Script.ContextualI64.SignedMin32()!=-2147483648L || t.ContextualI64Script.ContextualI64.ExplicitMin64()!=Long.MIN_VALUE || t.ContextualI64Script.ContextualI64.Local()!=-3L || t.ContextualI64Script.ContextualI64.Argument()!=-3L || t.ContextualI64Script.ContextualI64.Nested()!=4294967295L || t.ContextualI64Script.ContextualI64.Ordinary(Integer.MIN_VALUE)!=Integer.MIN_VALUE) throw new AssertionError("signed literal mismatch");
    return "PASS";
}).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
