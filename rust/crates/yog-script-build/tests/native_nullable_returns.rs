use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

#[test]
fn nullable_scalar_returns_preserve_all_supported_native_widths() {
    let output = lower_project(&[
        NativeSource {
            name: "ScalarReturns.ys",
            text: include_str!("fixtures/native_nullable_returns/ScalarReturns.ys"),
        },
        NativeSource {
            name: "ScalarCaller.ys",
            text: include_str!("fixtures/native_nullable_returns/ScalarCaller.ys"),
        },
        NativeSource {
            name: "MaybeValue.ys",
            text: include_str!("fixtures/native_nullable_returns/MaybeValue.ys"),
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.providers().is_empty());
    assert!(!output.requires_sdk());
    assert!(!output.code.contains(".clone()"));
    assert!(output.code.contains("Option<u64>"));
    let dir = std::env::temp_dir().join(format!("yog-nullable-returns-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    fs::write(
        &source,
        format!(
            "{}\n{}",
            output.code,
            include_str!("fixtures/native_nullable_returns/driver.rs.txt")
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stderr),
            output.code
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nullable_scalar_returns_do_not_extend_provider_or_parameter_abi() {
    for source in [
        "using Yog.Native; mod Bad { [Provide(\"test:nullable\")] public static i32? Run() => null; }",
        "mod Bad { public static i32 Run(i32? value) => value ?? 1; }",
        "public sealed class Bad { public i32? Value; }",
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Bad.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
}
