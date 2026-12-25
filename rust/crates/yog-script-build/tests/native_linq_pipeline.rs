use std::process::Command;

use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_linq_pipeline/PrimitiveQueries.ys");

#[test]
fn checked_primitive_pipeline_uses_one_traversal_and_matches_reference() {
    let code = lower("PrimitiveQueries.ys", SOURCE)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains(".iter().copied().filter("), "{code}");
    assert!(code.contains(".map("), "{code}");
    assert!(code.contains(".len() <= i32::MAX as usize"));
    assert!(code.contains(".fold(0i32, |count, _| count.wrapping_add(1))"));
    assert!(code.contains("i32::try_from(ys_iter.count())"));

    assert_eq!(code.matches(".collect::<Vec<_>>()").count(), 6, "{code}");
    let dir = std::env::temp_dir().join(format!("yog-native-pipeline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/rust_driver.txt")
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn refuses_effectful_fallible_or_escaping_pipelines() {
    for source in [
        "public readonly i32 Count(in i32[] a, i32 divisor) => a.Select(x => x / divisor).Count();",
        "public readonly i32 Count(in i32[] a) => a.Select(x => a[x]).Count();",
        "public readonly i32 Count(in i32[] a) => a.Count((x, i) => x > i);",
        "public readonly i32 Count(in i32[] a) => a.Where((x, i) => i > 0).Count();",
        "public readonly i32 Count(in i32[] a) { let query = a.Where(x => x > 0); return query.Count(); }",
        "public readonly i32 Count(in i32[] a) => a.Select(x => checked(x + 1)).Count();",
        "public readonly i32 Count(in i32[] a) => a.Count(x => { return x > 0; });",
        "public readonly i32 Count(in i32[] a) => a.Select(x => x / 0).Count();",
        "public readonly i32 Count(in i32[] a) => a.Select(x => x + a[0]).Count();",
    ] {
        let code = format!("using System.Linq; public sealed class Queries {{ {source} }}");
        assert!(lower("Queries.ys", &code).is_err(), "{source}");
    }
}
