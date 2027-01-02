//! Text inputs to value methods use the same borrowed contract as other methods.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 2] = [
    (
        "TextCounter.ys",
        r#"
public struct TextCounter(i32 count) {
    public i32 Count = count;
    public static TextCounter From(string value) => new TextCounter(value.Length);
    public readonly bool Matches(string value) => value.Length == Count;
    public readonly i32 Score(string left, string right) => left == right ? Count : left.Length + right.Length;
    public i32 Add(string value) {
        Count += value.Length;
        return Count;
    }
}
"#,
    ),
    (
        "Example.ys",
        r#"
mod Example {
    public static i32 Run(string left, string right) {
        let mut counter = TextCounter.From(left);
        if (!counter.Matches(left)) { return -1; }
        let score = counter.Score(left, right);
        return score + counter.Add(right);
    }
}
"#,
    ),
];

#[test]
fn value_methods_accept_borrowed_text_without_allocating() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("v_value: &str"));
    assert!(code.contains("v_left: &str"));
    assert!(!code.contains("to_owned") && !code.contains("String::"));
    let work = std::env::temp_dir().join(format!("yog-struct-text-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let values = ["", "alpha", "α😀", "a\0b", "é", "e\u{{301}}"];
    for left in values {{
        for right in values {{
            let l = left.encode_utf16().count() as i32;
            let r = right.encode_utf16().count() as i32;
            assert_eq!(ys_Run(left, right), if left == right {{ l }} else {{ l+r }} + l+r);
        }}
    }}
}}"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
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
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn text_value_methods_match_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            String[] values = {"", "alpha", "α😀", "a\0b", "é", "e\u0301"};
            for(String left : values) {
                for(String right : values) {
                    int l = left.length(), r = right.length();
                    if(t.ExampleScript.Example.Run(left,right) != (left.equals(right) ? l : l+r) + l+r) return "FAIL";
                }
            }
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn text_parameters_do_not_expand_value_storage_or_escape() {
    for source in [
        "public struct Bad(i32 x) { public i32 X = x; public readonly string Name(string value) => value; }",
        "public struct Bad(string text) { public string Text = text; }",
        "public struct Bad(i32 x) { public i32 X = x; public readonly i32 Change(ref string value) => value.Length; }",
        "public struct Bad(i32 x) { public i32 X = x; public readonly i32 Own(move string value) => value.Length; }",
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Bad.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
}
