//! Unchanged owned VLSI geometry, compiled without JNI or a runtime.
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

#[test]
fn actual_geometry_can_be_compiled_and_linked() {
    let files = [
        NativeSource {
            name: "FaceDirection.ys",
            text: include_str!("fixtures/native_classes/FaceDirection.ys"),
        },
        NativeSource {
            name: "BoardGeometry.ys",
            text: include_str!("fixtures/native_classes/BoardGeometry.ys"),
        },
    ];
    let generated = lower_project(&files).unwrap_or_else(|e| panic!("{e:#?}"));
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("yog-geometry-{}-{nonce}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("geometry.rs"), generated.code).unwrap();
    fs::write(
        dir.join("driver.rs"),
        include_str!("fixtures/native_classes/geometry-driver.rs.txt"),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let rlib = dir.join("libgeometry.rlib");
    let exe = dir.join(format!("driver{}", std::env::consts::EXE_SUFFIX));
    for options in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "--crate-type=rlib",
                "--crate-name=geometry",
            ])
            .args(options)
            .arg(dir.join("geometry.rs"))
            .arg("-o")
            .arg(&rlib)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(options)
            .arg(dir.join("driver.rs"))
            .arg("--extern")
            .arg(format!("geometry={}", rlib.display()))
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn borrowed_native_arrays_cannot_escape_or_rebind_and_readonly_borrows_cannot_mutate() {
    for source in [
        "public sealed class A { public i32 Bad(in i32[] values) { values[0] = 4; return values[0]; } }",
        "public sealed class A { public readonly i32[] Expose(in i32[] values) => values; }",
        "public sealed class A { public void Bad(ref i32[] values) { values = new i32[2]; } }",
        "public sealed class A { private i32[] values = new i32[0]; public void Bad(in i32[] input) { this.values = input; } }",
        "public sealed class A { public readonly i32 Bad(in i32 value) => value; }",
    ] {
        assert!(
            yog_script_build::native::lower("A.ys", source).is_err(),
            "{source}"
        );
    }
}
