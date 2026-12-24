use std::process::Command;

use yog_script_build::native::{NativeSource, lower_project};

const A: NativeSource<'_> = NativeSource {
    name: "Alpha.ys",
    text: "mod Alpha { public static i32 Add(i32 n) => n + 3; }",
};
const B: NativeSource<'_> = NativeSource {
    name: "Beta.ys",
    text: "mod Beta { public static i32 Twice(i32 n) => n * 2; }",
};

#[test]
fn emits_deterministic_multi_file_rust_and_runs_the_compiled_result() {
    let source = lower_project(&[B, A]).unwrap_or_else(|e| panic!("{e:#?}"));
    let ordered = lower_project(&[A, B]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(source.code, ordered.code);
    assert_eq!(source.exports, ordered.exports);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("yog-native-project-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("main.rs");
    std::fs::write(
        &path,
        format!(
            "{}\nfn main() {{ assert_eq!(ys_Add(7), 10); assert_eq!(ys_Twice(13), 26); }}",
            source.code
        ),
    )
    .unwrap();
    let exe = dir.join(format!("project{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let out = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&path)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn refuses_global_symbol_collisions_instead_of_emitting_invalid_rust() {
    let collision = NativeSource {
        name: "Collision.ys",
        text: "mod Collision { public static i32 Add(i32 n) => n - 1; }",
    };
    let errors = lower_project(&[collision, A]).err().expect("collision");
    let report = errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        report.contains("native symbol")
            && report.contains("Alpha.ys")
            && report.contains("Collision.ys"),
        "{report}"
    );
    let duplicated = lower_project(&[A, A]).err().expect("duplicate source");
    assert!(
        duplicated
            .iter()
            .any(|e| e.to_string().contains("duplicate native source filename"))
    );
}

#[test]
fn refuses_duplicate_provider_addresses_across_files() {
    let first = NativeSource {
        name: "First.ys",
        text: "using Yog.Native; mod First { [Provide(\"test:same\")] public static i32 FirstCall(i32 n) => n; }",
    };
    let second = NativeSource {
        name: "Second.ys",
        text: "using Yog.Native; mod Second { [Provide(\"test:same\")] public static i32 SecondCall(i32 n) => n; }",
    };
    let errors = lower_project(&[second, first])
        .err()
        .expect("export collision");
    let report = errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        report.contains("duplicate native export address")
            && report.contains("test:same")
            && report.contains("Second.ys"),
        "{report}"
    );
}

#[test]
fn reports_errors_for_each_file_without_partial_emission() {
    let invalid_a = NativeSource {
        name: "InvalidA.ys",
        text: "mod InvalidA { static i32 F() => missingAlpha; }",
    };
    let invalid_b = NativeSource {
        name: "InvalidB.ys",
        text: "mod InvalidB { static i32 G() => missingBeta; }",
    };
    let errors = lower_project(&[A, invalid_b, invalid_a])
        .err()
        .expect("invalid inputs");
    let report = errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        report.contains("InvalidA.ys") && report.contains("InvalidB.ys"),
        "{report}"
    );
    let nanite = NativeSource {
        name: "Forbidden.yns",
        text: A.text,
    };
    assert!(lower_project(&[B, nanite]).is_err());
    assert!(lower_project(&[]).is_err());
}

#[test]
fn native_provider_contract_matches_named_jvm_request_record() {
    use yog_script_build::native::{Scalar, WireType};
    let input = NativeSource {
        name: "Kernel.ys",
        text: "using Yog.Native; mod Kernel { [Provide(\"test:probe\")] public static f64[] Run(i32[] indices, f64 ratio, bool enabled, i64[] ticks, i64 epoch) => new f64[0]; }",
    };
    let output = lower_project(&[input]).unwrap();
    let provider = &output.providers()["test:probe"];
    assert_eq!(output.exports["test:probe"], provider.symbol);
    assert_eq!(provider.symbol, "ys_Run");
    assert_eq!(
        provider
            .parameters
            .iter()
            .map(|p| (p.name.as_str(), p.ty))
            .collect::<Vec<_>>(),
        [
            ("indices", WireType::Array(Scalar::I32)),
            ("ratio", WireType::Scalar(Scalar::F64)),
            ("enabled", WireType::Scalar(Scalar::Bool)),
            ("ticks", WireType::Array(Scalar::I64)),
            ("epoch", WireType::Scalar(Scalar::I64)),
        ]
    );
    assert_eq!(provider.reply, WireType::Array(Scalar::F64));
    assert_eq!(provider.reply.to_string(), "Vec<f64>");
}
