//! Read-only borrowing of checked nested indexed containers.
mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project};

const READ: &str = include_str!("fixtures/native_collections/NestedRead.ys");
const COORDINATE: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE: &str = include_str!("fixtures/native_record_lists/Sample.ys");

fn sources() -> [NativeSource<'static>; 3] {
    [
        NativeSource {
            name: "Coordinate.ys",
            text: COORDINATE,
        },
        NativeSource {
            name: "Sample.ys",
            text: SAMPLE,
        },
        NativeSource {
            name: "NestedRead.ys",
            text: READ,
        },
    ]
}

#[test]
fn native_nested_lists_borrow_and_read_exact_elements() {
    let code = lower_project(&sources())
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("&[Vec<i32>]"));
    assert!(code.contains("&[Vec<Vec<Vec<i32>>>]"));
    assert!(!code.contains("Box<"));
    assert!(code.contains("let v_selected = &(v_values[(v_row) as usize])[..];"));
    let dir = std::env::temp_dir().join(format!("yog-nested-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    let driver = include_str!("fixtures/native_collections/nested-driver.rs.txt");
    std::fs::write(&source, format!("{code}\n{driver}")).unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nested_lists_match_real_jvm() {
    let driver = include_str!("fixtures/native_collections/nested-driver.java.txt");
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("NestedRead.ys", READ),
        ],
        driver,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn owned_nested_storage_and_escaping_rows_remain_outside_the_native_subset() {
    for body in [
        "public static List<i32> Escape(in List<List<i32>> values) => values[0];",
        "public static List<i32> EscapeAlias(in List<List<i32>> values) { let row = values[0]; return row; }",
        "public static void WriteAlias(in List<List<i32>> values) { let row = values[0]; row.Add(3); }",
        "public static void ClearAlias(in List<List<i32>> values) { let row = values[0]; row.Clear(); }",
        "public static void IndexAlias(in List<List<i32>> values) { let row = values[0]; row[0] = 3; }",
        "public static i32 MutableAlias(in List<List<i32>> values) { let mut row = values[0]; return row[0]; }",
        "public static i32 Rebind(in List<List<i32>> values) { let row = values[0]; row = values[1]; return row[0]; }",
        "public static void Write(in List<List<i32>> values) { values[0][0] = 4; }",
        "public static void Write(in List<List<i32>> values) { values[0].Add(4); }",
        "public static i32 Owned(List<List<i32>> values) => values.Count;",
        "public static i32 Dynamic(in List<IEnumerable<i32>> values) => values.Count;",
        "public static i32 DynamicOuter(in IReadOnlyCollection<List<i32>> values) => values.Count;",
        "public static i32 AliasOuter(in List<List<i32>> values) { let other = values; return other.Count; }",
        "public static i32 NullRow(in List<List<i32>?> values) => values.Count;",
        "public static i32 Arbitrary(in List<List<Bad>> values) => values.Count;",
        "public static i32 Locals() { let values = new List<List<i32>>(); return values.Count; }",
        "public static Bad EscapeClass(in List<Bad> values) => values[0];",
    ] {
        let text = format!("public sealed class Bad {{ {body} }}");
        assert!(
            yog_script_build::native::lower("Bad.ys", &text).is_err(),
            "{text}"
        );
    }
}

#[test]
fn flat_self_typed_collection_is_a_readonly_loan() {
    let source = "public sealed class FlatRead { public static i32 Count(in List<FlatRead> values) => values.Count; }";
    let code = yog_script_build::native::lower("FlatRead.ys", source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("v_values: &[YsFlatRead]"), "{code}");
    let dir = std::env::temp_dir().join(format!("yog-flat-self-list-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let values = [YsFlatRead::new(), YsFlatRead::new(), YsFlatRead::new()];
    assert_eq!(YsFlatRead::ys_Count(&values), 3);
    assert_eq!(YsFlatRead::ys_Count(&[]), 0);
}}
"#
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
    if let Some(result) = support::run(
        &[("FlatRead.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var items = new dev.yog.script.collections.generic.List<t.FlatReadScript.FlatRead>();
        items.Add(new t.FlatReadScript.FlatRead());
        items.Add(new t.FlatReadScript.FlatRead());
        return Integer.toString(t.FlatReadScript.FlatRead.Count(items));
    }).get()"#,
    ) {
        assert_eq!(result, "2");
    }
}
