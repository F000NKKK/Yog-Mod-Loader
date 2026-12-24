mod support;
use std::process::Command;
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/NullableDictionary.ys");

#[test]
fn nullable_dictionary_is_lazy_on_jvm() {
    let Some(result) = support::run(
        &[("NullableDictionary.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
            var model = new t.NullableDictionaryScript.NullableDictionary();
            model.Put(1, Long.MIN_VALUE);
            if (model.Lookup(1) != Long.MIN_VALUE || model.Reads() != 1 || model.Defaults() != 0) return "present";
            if (model.Lookup(2) != 9_000_000_000L || model.Reads() != 2 || model.Defaults() != 1) return "missing";
            if (!model.Missing(2) || model.Missing(1) || !model.Present(1) || model.Present(2) || model.Reads() != 6) return "null checks";
            if (t.NullableDictionaryScript.NullableDictionary.Flag(true) || !t.NullableDictionaryScript.NullableDictionary.Flag(false)) return "boolean";
            if (Double.doubleToRawLongBits(t.NullableDictionaryScript.NullableDictionary.SignedZero()) != Long.MIN_VALUE) return "zero";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_dictionary_is_lazy_in_native_rust() {
    let code = lower("NullableDictionary.ys", SOURCE).unwrap().code;
    let work = std::env::temp_dir().join(format!("yog-native-nullable-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let source = work.join("probe.rs");
    std::fs::write(
        &source,
        format!(
            r#"{code}
fn main() {{
    let mut model = YsNullableDictionary::new();
    model.ys_Put(1, i64::MIN);
    assert_eq!(model.ys_Lookup(1), i64::MIN);
    assert_eq!((model.ys_Reads(), model.ys_Defaults()), (1, 0));
    assert_eq!(model.ys_Lookup(2), 9_000_000_000);
    assert_eq!((model.ys_Reads(), model.ys_Defaults()), (2, 1));
    assert!(model.ys_Missing(2) && !model.ys_Missing(1));
    assert!(model.ys_Present(1) && !model.ys_Present(2));
    assert_eq!(model.ys_Reads(), 6);
    assert!(!YsNullableDictionary::ys_Flag(true));
    assert!(YsNullableDictionary::ys_Flag(false));
    assert_eq!(YsNullableDictionary::ys_SignedZero().to_bits(), (-0.0f64).to_bits());
}}
"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn nullable_values_do_not_escape_the_supported_native_contract() {
    for source in [
        "public sealed class Bad { public static i32? Run() { let d = new Dictionary<i32,i32>(); return d.TryGetValue(0); } }",
        "public sealed class Bad { public static i32 Run() { let d = new Dictionary<i32,i32>(); let value = d.TryGetValue(0); return value ?? 1; } }",
        "public sealed class Bad { public static i32 Run(i32? value) => value ?? 1; }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}

#[test]
fn reifiable_reference_coalescing_is_lazy_on_jvm() {
    let source = include_str!("fixtures/native_collections/ReferenceCoalescing.ys");
    let Some(result) = support::run(
        &[("ReferenceCoalescing.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
            var model = new t.ReferenceCoalescingScript.ReferenceCoalescing();
            if (!model.Name().equals("fallback") || model.Other() == null || model.Calls() != 2) return "missing";
            model.Set("present");
            if (!model.Name().equals("present") || model.Other() != model.Other() || model.Calls() != 2) return "present";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
