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
        "mod M { public static i32 Unsupported(string x) => x.IndexOf('a'); }",
        "mod M { public static i32 Unsupported(Func<string,string> map,string text) => map(text).Length; }",
        "using Yog.Native; mod M { [Provide(\"test:text\")] public static i32 Export(string value) => value.Length; }",
        "mod M { public static i32 Invalid(string text) { let a = \"${text}\"; return a.Length; } }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}

const CONCAT_TEXT: &str = r#"
mod TextConcat {
    public static i32 Length(string x) => (x + "!").Length;
}
"#;

#[test]
fn concatenated_text_native_and_jvm_preserves_utf16_length() {
    let generated = lower("TextConcat.ys", CONCAT_TEXT).unwrap_or_else(|e| panic!("{e:#?}"));
    let work = std::env::temp_dir().join(format!("yog-text-concat-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    fs::write(
        &source,
        format!(
            r#"{}
fn main() {{
    for value in ["", "alpha", "α😀", "a\0b", "é", "e\u{{301}}"] {{
        assert_eq!(ys_Length(value), value.encode_utf16().count() as i32 + 1);
    }}
}}
"#,
            generated.code
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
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
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
    let Some(result) = support::run(
        &[("TextConcat.ys", CONCAT_TEXT)],
        r#"((java.util.function.Supplier<String>) () -> {
            for (String value : new String[]{"", "alpha", "α😀", "a\0b", "é", "e\u0301"}) {
                if (t.TextConcatScript.TextConcat.Length(value) != (value + "!").length()) return "FAIL";
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CLASS_TEXT: &str = r#"
public sealed class TextIdentity {
    private i32 _count = 0;
    private readonly bool Equal(string left, string right) => left == right;
    public readonly bool Same(string left, string right) => Equal(left, right);
    public i32 Observe(string left, string right) {
        if (Same(left, right)) { _count += 1; }
        return _count;
    }
    public readonly i32 Units(string value) => value.Length;
    public readonly bool Literal(string value) => Same(value, "alpha");
    public readonly void Visit(Action<string> visit, string text) { visit(text); }
}
"#;

#[test]
fn borrowed_text_class_methods_and_forwarding_native() {
    let generated = lower("TextIdentity.ys", CLASS_TEXT).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.code.contains("v_left: &str"));
    assert!(generated.code.contains("v_right: &str"));
    assert!(!generated.code.contains("String::") && !generated.code.contains("to_owned"));
    let work = std::env::temp_dir().join(format!("yog-class-text-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    fs::write(
        &source,
        format!(
            r#"{}
fn main() {{
    let mut policy = YsTextIdentity::new();
    let values = ["", "alpha", "Alpha", "α", "😀", "a\0b", "é", "e\u{{301}}", " "];
    let mut count = 0;
    for left in values {{ for right in values {{
        let copy = right.to_owned();
        let right = copy.as_str();
        assert_eq!(policy.ys_Same(left, right), left == right);
        if left == right {{ count += 1; }}
        assert_eq!(policy.ys_Observe(left, right), count);
        assert_eq!(policy.ys_Units(left), left.encode_utf16().count() as i32);
        assert_eq!(policy.ys_Literal(left), left == "alpha");
        policy.ys_Visit(|value| assert_eq!(value.as_ptr(), left.as_ptr()), left);
    }} }}
}}
"#,
            generated.code
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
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
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn borrowed_text_class_methods_jvm() {
    let Some(result) = support::run(
        &[("TextIdentity.ys", CLASS_TEXT)],
        r#"((java.util.function.Supplier<String>) () -> {
        var policy = new t.TextIdentityScript.TextIdentity();
        String[] ids = {"", "alpha", "Alpha", "α", "😀", "a\0b", "é", "e\u0301", " "};
        int count = 0;
        for (String x : ids) for (String y : ids) {
            boolean same = x.equals(y);
            if (same) count++;
            if (policy.Same(x, new String(y)) != same || policy.Observe(x, new String(y)) != count ||
                policy.Units(x) != x.length() || policy.Literal(x) != x.equals("alpha")) return "FAIL";
            policy.Visit(v -> { if (v != x) throw new AssertionError(); }, x);
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn class_text_does_not_expand_owned_or_escaping_abi() {
    for source in [
        "public sealed class C { private string _value = \"\"; public readonly i32 Size() => _value.Length; }",
        "public sealed class C { public readonly string Escape(string value) => value; }",
        "public sealed class C { public readonly i32 Size(ref string value) => value.Length; }",
        "public sealed class C { public readonly i32 Size(string value = \"\") => value.Length; }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}

const OWNED_TEXT: &str = r#"
public sealed class TextOwner {
    private readonly string _name;
    private readonly string _constant = "α😀";
    public TextOwner(string name) { _name = name; }
    public readonly bool Matches(string other) => _name == other;
    public readonly i32 Units() => _name.Length;
    public readonly i32 ConstantUnits() => _constant.Length;
    public readonly void Visit(Action<string> visit) { visit(this._name); }
    public static i32 Measure(string value) {
        let owner = new TextOwner(value);
        return owner.Units();
    }
}
"#;

#[test]
fn class_owns_immutable_text_and_lends_the_same_storage() {
    let generated = lower("TextOwner.ys", OWNED_TEXT).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.code.contains("f__name: String"));
    assert!(generated.code.contains("String::from(v_name)"));
    assert!(generated.code.contains("self.f__name.as_str()"));
    let work = std::env::temp_dir().join(format!("yog-owned-text-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    fs::write(
        &source,
        format!(
            r#"{}
fn main() {{
    for value in ["", "alpha", "α😀", "a\0b", "é", "e\u{{301}}"] {{
        let owner = {{ let source = String::from(value); YsTextOwner::new(&source) }};
        assert_eq!(owner.ys_Units(), value.encode_utf16().count() as i32);
        assert_eq!(owner.ys_ConstantUnits(), 3);
        assert_eq!(YsTextOwner::ys_Measure(value), value.encode_utf16().count() as i32);
        assert!(owner.ys_Matches(value));
        let mut address = None;
        owner.ys_Visit(|text| {{ assert_eq!(text, value); address = Some(text.as_ptr()); }});
        for _ in 0..100 {{ owner.ys_Visit(|text| assert_eq!(Some(text.as_ptr()), address)); }}
    }}
}}
"#,
            generated.code
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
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
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn class_owned_immutable_text_jvm_matches_native() {
    let Some(result) = support::run(
        &[("TextOwner.ys", OWNED_TEXT)],
        r#"((java.util.function.Supplier<String>) () -> {
            for (String value : new String[]{"", "alpha", "α😀", "a\0b", "é", "e\u0301"}) {
                var owner = new t.TextOwnerScript.TextOwner(value);
                if (!owner.Matches(value) || owner.Units() != value.length() ||
                    owner.ConstantUnits() != 3 || t.TextOwnerScript.TextOwner.Measure(value) != value.length()) return "FAIL";
                owner.Visit(text -> { if (text != value) throw new AssertionError(); });
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
