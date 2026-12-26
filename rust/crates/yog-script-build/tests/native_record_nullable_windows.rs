//! Nullable terminals on borrowed, proven immutable value-record windows.
mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project};

const COORDINATE: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE: &str = include_str!("fixtures/native_record_lists/Sample.ys");
const FLOAT_SAMPLE: &str = include_str!("fixtures/native_record_lists/FloatSample.ys");
const WINDOW: &str = include_str!("fixtures/native_record_lists/NullableRecordWindow.ys");

fn sources() -> [NativeSource<'static>; 4] {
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
            name: "FloatSample.ys",
            text: FLOAT_SAMPLE,
        },
        NativeSource {
            name: "NullableRecordWindow.ys",
            text: WINDOW,
        },
    ]
}

#[test]
fn nullable_record_windows_use_owned_options_without_allocations() {
    let code = lower_project(&sources())
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains(".expect(\"checked non-null record\")"));
    assert!(code.contains(".copied()"));
    assert!(!code.contains("Box<"));
    let dir =
        std::env::temp_dir().join(format!("yog-nullable-record-window-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    let driver = include_str!("fixtures/native_record_lists/nullable-window-driver.rs.txt");
    std::fs::write(&input, format!("{code}\n{driver}")).unwrap();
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
        let run = Command::new(&exe).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn same_nullable_record_windows_match_real_jvm() {
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("FloatSample.ys", FLOAT_SAMPLE),
            ("NullableRecordWindow.ys", WINDOW),
        ],
        include_str!("fixtures/native_record_lists/nullable-window-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_record_windows_keep_unsupported_semantics_rejected() {
    for body in [
        "public readonly FloatSample Run(in FloatSample[] a, FloatSample fallback) { let mut value = a.FirstOrDefault(); return value ?? fallback; }",
        "public readonly FloatSample? Run(in FloatSample[] a) => a.FirstOrDefault();",
        "public readonly FloatSample Run(in FloatSample[] a) { let value = a.FirstOrDefault(); return value; }",
        "public readonly FloatSample Run(in FloatSample[] a, FloatSample fallback, i32 divisor) => a.Take(1 / divisor).FirstOrDefault() ?? fallback;",
        "public readonly FloatSample Run(in FloatSample[] a, FloatSample fallback, i32 divisor) => a.ElementAtOrDefault(1 / divisor) ?? fallback;",
        "public readonly FloatSample Run(in FloatSample[] a, FloatSample fallback) => a.Where(x => x.SampleValue.Power > 0).FirstOrDefault() ?? fallback;",
        "public readonly Bad Run(in Bad[] a, Bad fallback) => a.FirstOrDefault() ?? fallback;",
    ] {
        let text = format!("using System.Linq; public sealed class Bad {{ {body} }}");
        let records = sources();
        assert!(
            lower_project(&[
                records[0],
                records[1],
                records[2],
                NativeSource {
                    name: "Bad.ys",
                    text: &text
                }
            ])
            .is_err(),
            "{text}"
        );
    }
}

#[test]
fn nullable_record_window_does_not_bypass_checked_identity_or_layout() {
    let custom = NativeSource {
        name: "Custom.ys",
        text: "public record Custom(i32 Value) { public readonly i32 hashCode() => 5; }",
    };
    let nested = NativeSource {
        name: "Nested.ys",
        text: "public record Nested(Custom Value);",
    };
    for element in ["Custom", "Nested"] {
        let text = format!(
            "using System.Linq; public sealed class Bad {{ public static bool Missing(in {element}[] values) => values.FirstOrDefault() == null; }}"
        );
        assert!(
            lower_project(&[
                custom,
                nested,
                NativeSource {
                    name: "Bad.ys",
                    text: &text
                }
            ])
            .is_err(),
            "{element}"
        );
    }
    let records = sources();
    let shadowed = "public static class Enumerable { public static T? FirstOrDefault<T>(this in T[] values) => null; } public sealed class Bad { public static bool Missing(in FloatSample[] values) => values.FirstOrDefault() == null; }";
    assert!(
        lower_project(&[
            records[0],
            records[1],
            records[2],
            NativeSource {
                name: "Bad.ys",
                text: shadowed
            }
        ])
        .is_err()
    );
}
