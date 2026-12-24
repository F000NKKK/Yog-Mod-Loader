//! The same scalar dictionary source is compiled to actual native Rust and JVM.
mod support;
use std::process::Command;

use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/ScalarDictionary.ys");

#[test]
fn scalar_dictionary_preserves_lookup_mutation_eager_arguments_and_failures() {
    let code = lower("ScalarDictionary.ys", SOURCE).unwrap().code;
    assert!(code.contains("::std::collections::HashMap<i64, i64>"));
    assert!(!code.contains("Box<"));
    let work = std::env::temp_dir().join(format!("yog-native-dictionary-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let path = work.join("probe.rs");
    std::fs::write(
        &path,
        format!(
            r#"{code}
fn main() {{
    let mut model = YsScalarDictionary::new();
    for key in [i64::MIN, -9, 0, 1, i64::MAX] {{
        assert_eq!(model.ys_Lookup(key), 9_000_000_000);
    }}
    assert_eq!(model.ys_Calls(), 20);
    model.ys_Put(1, 7_000_000_000);
    assert_eq!(model.ys_Get(1, -3), 7_000_000_000);
    assert_eq!(model.ys_Stored(), 1);
    assert_eq!(model.ys_GetWithEffect(1), 7_000_000_000);
    assert_eq!(model.ys_Calls(), 21);
    let mut other = YsScalarDictionary::new();
    assert_eq!(other.ys_Get(1, -3), -3);
    other.ys_Put(1, 42);
    assert!(model.ys_Remove(1));
    assert_eq!(model.ys_Stored(), 0);
    assert_eq!(other.ys_Get(1, -3), 42);
    assert!(YsScalarDictionary::ys_Floating());
    assert!(YsScalarDictionary::ys_Boolean());
    assert!(std::panic::catch_unwind(YsScalarDictionary::ys_Duplicate).is_err());
    assert!(std::panic::catch_unwind(YsScalarDictionary::ys_Missing).is_err());
}}
"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&path)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(&exe).output().unwrap().status.success());
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn scalar_dictionary_matches_actual_jvm() {
    let Some(result) = support::run(
        &[("ScalarDictionary.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var model = new t.ScalarDictionaryScript.ScalarDictionary();
        for (long key : new long[]{Long.MIN_VALUE, -9, 0, 1, Long.MAX_VALUE}) {
            if (model.Lookup(key) != 9_000_000_000L) return "lookup";
        }
        if (model.Calls() != 20) return "argument evaluation";
        model.Put(1, 7_000_000_000L);
        if (model.Get(1,-3L) != 7_000_000_000L || model.Stored() != 1 || model.GetWithEffect(1) != 7_000_000_000L || model.Calls() != 21) return "field storage";
        var other = new t.ScalarDictionaryScript.ScalarDictionary();
        if (other.Get(1,-3L) != -3L) return "aliased field";
        other.Put(1,42L);
        if (!model.Remove(1) || model.Stored() != 0 || other.Get(1,-3L) != 42L) return "field lifetime";
        if (!t.ScalarDictionaryScript.ScalarDictionary.Floating() ||
            !t.ScalarDictionaryScript.ScalarDictionary.Boolean()) return "equality";
        try { t.ScalarDictionaryScript.ScalarDictionary.Duplicate(); return "duplicate accepted"; } catch (IllegalArgumentException ex) {}
        try { t.ScalarDictionaryScript.ScalarDictionary.Missing(); return "missing accepted"; } catch (IllegalArgumentException ex) {}
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn native_dictionary_rejects_order_observation_and_aliasing() {
    for source in [
        "public sealed class Bad { public static i32 Run() { let mut d = new Dictionary<i32,i32>(); let other = d; return other.Count; } }",
        "public sealed class Bad { public static i32 Run() { let mut d = new Dictionary<i32,i32>(); foreach (let key in d.Keys) { return key; } return 0; } }",
        "public sealed class Bad { public static Dictionary<i32,i32> Run() => new Dictionary<i32,i32>(); }",
        "public sealed class Bad { public static i32 Run(in Dictionary<i32,i32> d) => d.Count; }",
        "public sealed class Bad { public static i32 Run() { let mut d = new Dictionary<f64,i32>(); d.Add(1.0,2); return d.Count; } }",
        "public sealed class Bad { public static i32 Run() { let mut d = new Dictionary<i32,i32>(); d.Add(1,2); d[1] += 3; return d[1]; } }",
        "public sealed class Bad { private readonly Dictionary<i32,i32> _map = new Dictionary<i32,i32>(); public void Mutate() { _map.Clear(); } }",
        "public sealed class Bad { private Dictionary<i32,i32> _map = new Dictionary<i32,i32>(); public readonly void Mutate() { _map[1] = 2; } }",
        "public sealed class Bad { private Dictionary<i32,i32> _map = new Dictionary<i32,i32>(); public Dictionary<i32,i32> Escape() => _map; }",
        "public class Dictionary<K,V> {} public sealed class Bad { public static i32 Run() { let d = new Dictionary<i32,i32>(); return 0; } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
