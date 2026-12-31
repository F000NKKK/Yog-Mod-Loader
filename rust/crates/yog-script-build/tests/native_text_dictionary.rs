//! Text keys use one owned dictionary with allocation-free borrowed lookups.
mod support;
use std::process::Command;

use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/TextDictionary.ys");

#[test]
fn text_dictionary_owns_keys_and_borrows_queries_in_native_rust() {
    let code = lower("TextDictionary.ys", SOURCE).unwrap().code;
    assert!(code.contains("::std::collections::HashMap<::std::string::String, f64>"));
    let work =
        std::env::temp_dir().join(format!("yog-native-text-dictionary-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let path = work.join("probe.rs");
    std::fs::write(
        &path,
        format!(
            r#"{code}
use std::alloc::{{GlobalAlloc, Layout, System}};
use std::sync::atomic::{{AtomicUsize, Ordering}};
struct CountAlloc;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for CountAlloc {{
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {{
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe {{ System.alloc(layout) }}
    }}
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {{
        unsafe {{ System.dealloc(ptr, layout) }}
    }}
}}
#[global_allocator]
static GLOBAL: CountAlloc = CountAlloc;
fn main() {{
    let mut model = YsTextDictionary::new();
    for key in ["", "copper", "Ключ", "é", "e\u{{301}}", "🧪"] {{
        let temporary = key.to_owned();
        model.ys_Put(&temporary, 1.5);
        drop(temporary);
        assert!(model.ys_Contains(key));
        assert_eq!(model.ys_Get(key), 1.5);
        assert!(!model.ys_TryAdd(key, 2.5));
        assert!(YsTextDictionary::ys_Local(key));
    }}
    assert_eq!(model.ys_Count(), 6);
    let before = ALLOCS.load(Ordering::Relaxed);
    for _ in 0..1024 {{
        assert_eq!(model.ys_Get("Ключ"), 1.5);
        assert_eq!(model.ys_Lookup("é", 9.0), 1.5);
        assert_eq!(model.ys_GetOr("missing", 9.0), 9.0);
        assert!(model.ys_Contains("🧪"));
        assert!(!model.ys_Contains("missing"));
    }}
    assert_eq!(ALLOCS.load(Ordering::Relaxed), before);
    assert!(model.ys_Remove("e\u{{301}}"));
    assert!(!model.ys_Remove("e\u{{301}}"));
    assert_eq!(model.ys_Get("é"), 1.5);
    model.ys_Clear();
    assert_eq!(model.ys_Count(), 0);
    assert!(std::panic::catch_unwind(|| YsTextDictionary::ys_Duplicate("é")).is_err());
    assert!(std::panic::catch_unwind(|| model.ys_Get("missing")).is_err());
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
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(&exe).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn text_dictionary_matches_actual_jvm() {
    let Some(result) = support::run(
        &[("TextDictionary.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var model = new t.TextDictionaryScript.TextDictionary();
        for (String key : new String[]{"", "copper", "Ключ", "é", "e\u0301", "🧪"}) {
            model.Put(new String(key), 1.5);
            if (!model.Contains(key) || model.Get(key) != 1.5 || model.TryAdd(key, 2.5) ||
                !t.TextDictionaryScript.TextDictionary.Local(key)) return "lookup";
        }
        if (model.Count() != 6 || model.Lookup("é", 9.0) != 1.5 ||
            model.GetOr("missing", 9.0) != 9.0) return "count/fallback";
        if (!model.Remove("e\u0301") || model.Remove("e\u0301") || model.Get("é") != 1.5) return "remove";
        model.Clear();
        if (model.Count() != 0) return "clear";
        try { t.TextDictionaryScript.TextDictionary.Duplicate("é"); return "duplicate accepted"; } catch (IllegalArgumentException ex) {}
        try { model.Get("missing"); return "missing accepted"; } catch (IllegalArgumentException ex) {}
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
