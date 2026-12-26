//! Read-only borrowing of non-null jagged arrays preserves their nesting.
mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project};

const READ: &str = include_str!("fixtures/native_collections/JaggedRead.ys");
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
            name: "JaggedRead.ys",
            text: READ,
        },
    ]
}

#[test]
fn native_jagged_arrays_borrow_and_read_exact_elements() {
    let code = lower_project(&sources())
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("&[Vec<i32>]"));
    assert!(code.contains("&[Vec<Vec<Vec<i32>>>]"));
    assert!(code.contains("let v_selected = &(v_values[(v_row) as usize])[..];"));
    let dir = std::env::temp_dir().join(format!("yog-jagged-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    let driver = include_str!("fixtures/native_collections/jagged-driver.rs.txt");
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
fn jagged_reads_match_real_jvm() {
    let driver = include_str!("fixtures/native_collections/jagged-driver.java.txt");
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("JaggedRead.ys", READ),
        ],
        driver,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn owned_jagged_storage_and_escaping_rows_remain_outside_the_native_subset() {
    for body in [
        "public static i32[] Escape(in i32[][] values) => values[0];",
        "public static i32[] EscapeAlias(in i32[][] values) { let row = values[0]; return row; }",
        "public static void WriteAlias(in i32[][] values) { let row = values[0]; row[0] = 3; }",
        "public static i32 MutableAlias(in i32[][] values) { let mut row = values[0]; return row[0]; }",
        "public static i32 Owned(i32[] values) => values[0]; public static i32 MoveAlias(in i32[][] values) { let row = values[0]; return Owned(row); }",
        "public static void Mutate(ref i32[] values) { values[0] = 3; } public static void RefAlias(in i32[][] values) { let row = values[0]; Mutate(ref row); }",
        "public static void Write(in i32[][] values) { values[0][0] = 4; }",
        "public static void Write(ref i32[][] values) { values[0][0] = 4; }",
        "public static i32 ByValue(i32[][] values) => values.Length;",
        "public static i32 Owned(i32[] values) => values[0]; public static i32 MoveRow(in i32[][] values) => Owned(values[0]);",
        "public static i32 DynamicLeaf(in IEnumerable<i32>[] values) => values.Length;",
        "public static i32 NullRow(in i32[]?[] values) => values[0].Length;",
        "public static i32 Arbitrary(in Bad[][] values) => values.Length;",
    ] {
        let text = format!("public sealed class Bad {{ {body} }}");
        assert!(
            yog_script_build::native::lower("Bad.ys", &text).is_err(),
            "{text}"
        );
    }
}
