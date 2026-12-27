//! The same valid-Unicode texts are tested at native and real JVM boundaries.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;
const SOURCE: &str = include_str!("fixtures/native_text/TextProbe.ys");

#[test]
fn borrowed_text_native_utf16_positions_and_callback_identity() {
    let generated = lower("TextProbe.ys", SOURCE).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.code.contains("impl FnMut(&str) -> ()"));
    assert!(generated.code.contains("impl FnMut(&str) -> i32"));
    assert!(
        !generated.code.contains("String::")
            && !generated.code.contains("to_owned")
            && !generated.code.contains("Vec<")
            && !generated.code.contains("yog_api")
    );
    let work = std::env::temp_dir().join(format!("yog-text-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    fs::write(
        &source,
        format!(
            "{}\n{}",
            generated.code,
            include_str!("fixtures/native_text/native_driver.txt")
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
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
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(&exe).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "PASS");
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn borrowed_text_jvm_matches_native_utf16() {
    let Some(result) = support::run(
        &[("TextProbe.ys", SOURCE)],
        include_str!("fixtures/native_text/jvm_driver.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn ownership_boundary_and_unsupported_string_operations_are_not_silently_lowered() {
    for source in [
        "mod M { public static string Escape(string text) => text; }",
        "mod M { public static i32 Unsupported(string x) => x.Substring(1).Length; }",
        "mod M { public static i32 Unsupported(string x) => (x + \"!\").Length; }",
        "mod M { public static i32 Unsupported(string x) => x.IndexOf('a'); }",
        "mod M { public static i32 Unsupported(Func<string,string> map,string text) => map(text).Length; }",
        "using Yog.Native; mod M { [Provide(\"test:text\")] public static i32 Export(string value) => value.Length; }",
        "mod M { public static i32 Invalid(string text) { let a = \"${text}\"; return a.Length; } }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}
