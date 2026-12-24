//! Detached projected vertices use the same checked math on both backends.
mod support;

use std::process::Command;

use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: &[(&str, &str)] = &[
    (
        "ProjectedVertex.ys",
        include_str!("fixtures/native_records/ProjectedVertex.ys"),
    ),
    (
        "ProjectedTriangle.ys",
        include_str!("fixtures/native_records/ProjectedTriangle.ys"),
    ),
    (
        "ProjectedSurface.ys",
        include_str!("fixtures/native_records/ProjectedSurface.ys"),
    ),
];

#[test]
fn native_projected_records_and_math_preserve_binary32() {
    let files: Vec<_> = SOURCES
        .iter()
        .map(|(name, text)| NativeSource { name, text })
        .collect();
    let output = lower_project(&files)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(!output.contains("Vec<"));
    assert!(!output.contains("Box<"));
    assert!(!output.contains("as f64"), "{output}");
    assert!(output.contains(".sqrt()"));
    let dir = std::env::temp_dir().join(format!("yog-projected-geometry-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.rs");
    std::fs::write(
        &path,
        format!(
            "{output}\n{}",
            include_str!("fixtures/native_records/projected-geometry-driver.rs.txt")
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&path)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn jvm_projected_records_have_the_same_value_semantics() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/native_records/projected-geometry-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn authored_math_is_not_a_bundled_intrinsic() {
    let source = "public sealed class Math { public static f64 Sqrt(f64 x) => x; }";
    let other = yog_script_analyze::declarations("Math.ys", source, Default::default());
    let others = [other.as_slice()];
    let checked = yog_script_analyze::check_in(
        "Probe.ys",
        "public sealed class Probe { public f32 Compute(f32 x) => (f32)Math.Sqrt((f64)x); }",
        yog_script_analyze::Env {
            others: &others,
            ..Default::default()
        },
    );
    assert!(!checked.types.library_math());
    assert!(lower_project(&[
        NativeSource { name: "Math.ys", text: source },
        NativeSource { name: "Probe.ys", text: "public sealed class Probe { public f32 Compute(f32 x) => (f32)Math.Sqrt((f64)x); }" },
    ]).is_err());
}

#[test]
fn record_synthesized_members_do_not_gain_unimplemented_native_abi() {
    assert!(lower_project(&[
        NativeSource { name: "ProjectedVertex.ys", text: SOURCES[0].1 },
        NativeSource { name: "Probe.ys", text: "public sealed class Probe { public i32 Hash(ProjectedVertex value) => value.GetHashCode(); }" },
    ]).is_err());
}
