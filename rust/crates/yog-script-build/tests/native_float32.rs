//! Binary32 physics/graphics operations across the real native and JVM emitters.
mod support;

use std::process::Command;
use yog_script_build::native::{NativeSource, lower, lower_project};

const SOURCE: &str = include_str!("fixtures/native_classes/FloatSurface.ys");
const VIEWPORT: &str = include_str!("fixtures/native_classes/FloatViewport.ys");

#[test]
fn float32_native_arithmetic_and_borrowed_depth_keep_exact_bits() {
    let output = lower_project(&[
        NativeSource {
            name: "FloatSurface.ys",
            text: SOURCE,
        },
        NativeSource {
            name: "FloatViewport.ys",
            text: VIEWPORT,
        },
    ])
    .unwrap()
    .code;
    assert!(output.contains("&mut [f32]"));
    assert!(output.contains("&[f32]"));
    assert!(output.contains("f32::from_bits(0x3f800001u32)"));
    let dir = std::env::temp_dir().join(format!("yog-native-f32-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(
        &source,
        format!(
            "{output}\n{}",
            include_str!("fixtures/native_classes/float-surface-driver.rs.txt")
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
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
fn float32_jvm_has_the_same_scalar_and_depth_semantics() {
    let Some(result) = support::run(
        &[("FloatSurface.ys", SOURCE), ("FloatViewport.ys", VIEWPORT)],
        include_str!("fixtures/native_classes/float-surface-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn local_float32_does_not_change_service_abi_or_enable_unchecked_features() {
    for source in [
        "mod M { [Provide(\"test:f32\")] static f32 F(f32 n) => n; }",
        "mod M { [Provide(\"test:f32\")] static f32[] F(f32[] n) => n; }",
        "public sealed class C { public f32 F(f32 n, f64 m) => n + m; }",
        "public sealed class C { public f32 F() => 1e40f32; }",
        "public sealed class C { public f32 F() => 1e-1000f32; }",
        "public sealed class C { public f32[] F(ref f32[] x) => x; }",
        "public sealed class C { public void Touch(ref f32[] x, in f32[] y) { x[0] = y[0]; } public void F(ref f32[] x) { Touch(ref x, in x); } }",
        "public sealed class C { public void F(ref f32[] x) { x = new f32[2]; } }",
        "public sealed class C { private List<f32> _values = new List<f32>(); }",
        "public sealed class C { public i32 F(f32 x) { checked { return (i32)x; } } }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}
