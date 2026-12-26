//! Concrete byte lists retain unsigned element semantics on both backends.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/ByteList.ys");

#[test]
fn byte_list_owns_exact_native_storage() {
    let generated = lower("ByteList.ys", SOURCE).unwrap().code;
    assert!(generated.contains("f__bytes: Vec<u8>"));
    assert!(generated.contains("v_values: &[u8]"));
    let directory =
        std::env::temp_dir().join(format!("yog-native-byte-list-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("main.rs");
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        format!(
            "{generated}\n{}",
            include_str!("fixtures/native_collections/byte-list-driver.rs.txt")
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(&executable).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn byte_list_matches_real_jvm() {
    let Some(result) = support::run(
        &[("ByteList.ys", SOURCE)],
        include_str!("fixtures/native_collections/byte-list-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn byte_list_does_not_enable_unproven_views_or_aliases() {
    for source in [
        "public sealed class Bad { public static i32 Read(in IReadOnlyList<u8> values) => values.Count; }",
        "public sealed class Bad { public static i32 Read(in List<List<u8>> values) => values.Count; }",
        "public sealed class Bad { public static void Write(in List<u8> values) { values.Add(1u8); } }",
        "public sealed class Bad { public static void Write(in List<u8> values) { values[0] = 1u8; } }",
        "public sealed class Bad { public static void Clear(in List<u8> values) { values.Clear(); } }",
        "public sealed class Bad { public static List<u8> Escape(in List<u8> values) => values; }",
        "public sealed class Bad { public static i32 Alias(in List<u8> values) { let other = values; return other.Count; } }",
        "public sealed class Bad { public static i32 Read(in List<u8>[] values) => values[0].Count; }",
        "public sealed class Bad { private List<u8> _bytes = new List<u8>(); public readonly void Write() { _bytes.Add(1u8); } }",
        "public sealed class Bad { public static i32 Read() { let values = new List<u8>(); let alias = values; return alias.Count; } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
