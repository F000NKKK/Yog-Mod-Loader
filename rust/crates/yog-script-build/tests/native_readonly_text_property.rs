//! An immutable owned text field can be read without copying the receiver.
mod support;
use yog_script_build::native::{NativeSource, lower_project};
const SOURCE: &str = r#"
public sealed class Entry {
    private readonly string _name;
    public Entry(move string name) { _name = move name; }
    public string Name => _name;
    public readonly bool Matches(string other) => Name == other;
}
"#;
const READER: &str = r#"
public sealed class Reader {
    public readonly bool Has(in Entry entry, string expected) => entry.Name == expected;
}"#;
#[test]
fn readonly_text_field_property_preserves_buffer_and_jvm_value() {
    let code = lower_project(&[
        NativeSource {
            name: "Entry.ys",
            text: SOURCE,
        },
        NativeSource {
            name: "Reader.ys",
            text: READER,
        },
    ])
    .unwrap()
    .code;
    let directory = std::env::temp_dir().join(format!("yog-text-property-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("probe.rs");
    std::fs::write(
        &source,
        format!(
            r#"{code}
fn main() {{
    let data = String::from("тест 😀");
    let ptr = data.as_ptr();
    let entry = YsEntry::new(data);
    assert_eq!(entry.ys_Name().as_ptr(),ptr);
    assert!(entry.ys_Matches("тест 😀"));
    assert!(YsReader::new().ys_Has(&entry, "тест 😀"));
}}
"#
        ),
    )
    .unwrap();
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let out = std::process::Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(std::process::Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(directory).unwrap();
    if let Some(result) = support::run(
        &[("Entry.ys", SOURCE), ("Reader.ys", READER)],
        r#"new t.ReaderScript.Reader().Has(new t.EntryScript.Entry("тест 😀"), "тест 😀") ? "PASS" : "FAIL""#,
    ) {
        assert_eq!(result, "PASS");
    }
}
#[test]
fn text_property_cannot_lend_mutable_or_temporary_storage() {
    for source in [
        SOURCE.replace("private readonly", "private"),
        SOURCE.replace("Name => _name", "Name => \"temporary\""),
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Entry.ys",
                text: &source
            }])
            .is_err()
        );
    }
}
