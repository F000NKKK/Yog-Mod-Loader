//! Widen unsigned authored widths directly, without intermediate signed casts.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class UnsignedWidening {
    public static u16 ByteToShort(u8 value) => (u16)value;
    public static u32 ByteToWord(u8 value) => (u32)value;
    public static u32 ShortToWord(u16 value) => (u32)value;
}
"#;

#[test]
fn unsigned_widening_preserves_every_source_value() {
    let code = lower("UnsignedWidening.ys", SOURCE).unwrap().code;
    let root = std::env::temp_dir().join(format!("yog-unsigned-widening-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    for value in 0..=u8::MAX {{
        assert_eq!(YsUnsignedWidening::ys_ByteToShort(value), u16::from(value));
        assert_eq!(YsUnsignedWidening::ys_ByteToWord(value), u32::from(value));
    }}
    for value in 0..=u16::MAX {{
        assert_eq!(YsUnsignedWidening::ys_ShortToWord(value), u32::from(value));
    }}
}}"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for level in ["0", "3"] {
        let exe = root.join(format!("probe-{level}{}", std::env::consts::EXE_SUFFIX));
        let result = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "-C",
                &format!("opt-level={level}"),
            ])
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(exe).status().unwrap().success());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unsigned_widening_matches_real_jvm() {
    let Some(result) = support::run(
        &[("UnsignedWidening.ys", SOURCE)],
        r#"
((java.util.function.Supplier<String>) () -> {
    for(int value=0;value<=255;value++) {
        if(t.UnsignedWideningScript.UnsignedWidening.ByteToShort(value)!=value ||
           t.UnsignedWideningScript.UnsignedWidening.ByteToWord(value)!=value) return "byte";
    }
    for(int value=0;value<=65535;value++) {
        if(t.UnsignedWideningScript.UnsignedWidening.ShortToWord(value)!=value) return "short";
    }
    return "PASS";
}).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
