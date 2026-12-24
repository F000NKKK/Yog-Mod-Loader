//! Owned List storage is lowered without wrappers or aliases. A borrowed
//! indexed interface has an ordinary slice ABI for the supported subset.
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/Query.ys");

#[test]
fn native_list_and_readonly_indexed_view_compile_and_run() {
    let code = lower("Query.ys", SOURCE).unwrap().code;
    assert!(code.contains("Vec::<i32>::new()"));
    assert!(code.contains("v_values: &[i32]"));
    assert!(!code.contains("Box<"));
    assert!(code.contains("for &v_value in (v_values).iter()"));
    let work = std::env::temp_dir().join(format!("yog-native-collections-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(YsQuery::ys_Build(12), [13,8]);
    assert_eq!(YsQuery::ys_Read(&[12,8]), 14);
    assert_eq!(YsQuery::ys_ReadList(), 5);
    assert_eq!(YsQuery::ys_ReadArray(&[12,8]), 14);
    assert!(YsQuery::ys_Same(&[12,8], &[12,8]));
    assert!(!YsQuery::ys_Same(&[12,8], &[12,9]));
    assert!(YsQuery::ys_NonEmpty(&[12,8]));
    assert!(!YsQuery::ys_NonEmpty(&[]));
    assert_eq!(YsQuery::ys_Find(&[12,8], 8), 1);
    assert_eq!(YsQuery::ys_Find(&[12,8], 99), -1);
    assert_eq!(YsQuery::ys_CopyAndAppend(&[12,8]), [8,8,12]);
    assert_eq!(YsQuery::ys_FindFloating(&[f64::NAN,-0.0,0.0], f64::from_bits(0x7ff0000000000001)), 0);
    assert_eq!(YsQuery::ys_FindFloating(&[f64::NAN,-0.0,0.0], 0.0), 2);
    assert_eq!(YsQuery::ys_FromArray(&[1,-1,2,99,4]), 3);
    assert_eq!(YsQuery::ys_FromList(&[1,2,3]), 6);
    assert_eq!(YsQuery::ys_CountedArray(&[1,2,3]), 9);
    assert_eq!(YsQuery::ys_CountedList(&[]), 0);
    assert!(YsQuery::ys_AnyEnumerable(&[0]));
    assert!(!YsQuery::ys_AnyEnumerable(&[]));
    assert_eq!(YsQuery::ys_CopyEnumerable(&[5,7]), [5,7]);
}}
"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let build = std::process::Command::new(rustc)
        .args(["--edition=2024", "-D", "warnings", "-O"])
        .arg(&input)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}\n{code}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn native_list_rejects_aliasing_escape_and_borrowed_mutation() {
    for source in [
        "public sealed class Bad { public static i32 Alias(in List<i32> list) { let other = list; return other.Count; } }",
        "public sealed class Bad { public static void Mutate(in List<i32> list) { list.Add(1); } }",
        "public sealed class Bad { public static List<i32> Escape() => new List<i32>(); }",
        "public sealed class Bad { public static void Mutate(in IReadOnlyList<i32> list) { list[0] = 2; } }",
        "public sealed class Bad { public static void Mutate(in i32[] values) { foreach (let mut value in values) { value = 2; } } }",
        "public sealed class Bad { public static i32[] Escape(in IEnumerable<i32> values) { let other = values; return other.ToArray(); } }",
        "public interface IEnumerable<T> {} public sealed class Bad { public static void Iterate(in IEnumerable<i32> values) { foreach (let value in values) {} } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
