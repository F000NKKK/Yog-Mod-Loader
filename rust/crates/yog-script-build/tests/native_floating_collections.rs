//! Real YS source exercises the same boxed floating collection contract on
//! the JVM and the native scalar-specialized backend.
mod support;
use std::process::Command;
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/FloatingCollections.ys");

#[test]
fn float_collections_are_unboxed_and_preserve_boxed_equality() {
    let code = lower("FloatingCollections.ys", SOURCE).unwrap().code;
    assert!(code.contains("HashMap<u32, f32>"));
    assert!(code.contains("HashMap<u64, i32>"));
    assert!(code.contains("Vec<f32>"));
    assert!(!code.contains("Box<"));
    let work = std::env::temp_dir().join(format!("yog-float-collections-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_collections/floating-collections-driver.rs.txt")
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(&exe).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn float_collections_match_real_jvm() {
    let Some(result) = support::run(
        &[("FloatingCollections.ys", SOURCE)],
        include_str!("fixtures/native_collections/floating-collections-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
