//! Owned strings can cross a constructor without allocating a second buffer.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 2] = [
    (
        "Label.ys",
        r#"public sealed class Label {
        private readonly string _text;
        public Label(move string text) { _text = move text; }
        public readonly i32 Length() => _text.Length;
    }"#,
    ),
    (
        "Factory.ys",
        r#"public sealed class Factory {
        public readonly i32 Count(move string text) {
            let item = new Label(move text);
            return item.Length();
        }
        public readonly i32 Relay(move string text) => Count(move text);
    }"#,
    ),
];

#[test]
fn moves_original_text_buffer() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(
        !code.contains("String::from(") && !code.contains(".clone()"),
        "{code}"
    );
    let directory = std::env::temp_dir().join(format!("yog-owned-text-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("probe.rs");
    std::fs::write(
        &source,
        format!(
            r#"{code}
fn main() {{
    let factory = YsFactory::new();
    let text = String::from("Hello 🌍");
    let ptr = text.as_ptr();
    let label = YsLabel::new(text);
    assert_eq!(label.f__text.as_ptr(), ptr);
    assert_eq!(label.ys_Length(), 8);
    assert_eq!(factory.ys_Relay("東京".to_string()), 2);
}}"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let result = std::process::Command::new(&rustc)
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
        assert!(std::process::Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(directory).unwrap();
    if let Some(result) = support::run(
        &SOURCES,
        r#"Integer.toString(new t.FactoryScript.Factory().Relay("東京"))"#,
    ) {
        assert_eq!(result, "2");
    }
}

#[test]
fn rejects_borrowed_or_repeated_move() {
    for source in [
        "public sealed class Bad { public i32 Run(string text) { let item = new Label(move text); return item.Length(); } }",
        "public sealed class Bad { public i32 Run(move string text) { let a = new Label(move text); let b = new Label(move text); return a.Length() + b.Length(); } }",
        "public sealed class Bad { public i32 Run(move string text) { let a = new Label(move text); return text.Length + a.Length(); } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: SOURCES[0].0,
                    text: SOURCES[0].1
                },
                NativeSource {
                    name: "Bad.ys",
                    text: source
                }
            ])
            .is_err(),
            "{source}"
        );
    }
}
