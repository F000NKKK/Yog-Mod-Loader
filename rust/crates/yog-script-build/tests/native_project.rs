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
fn same_member_names_use_checked_owners_and_keep_unique_host_symbols() {
    let a = NativeSource {
        name: "First.ys",
        text: r#"using Yog.Native;
mod First {
    const i32 Bias = 3;
    private static i32 Adjust(i32 n) => n + Bias;
    public static i32 Read(i32 n) => Adjust(n);
    [Provide("test:first")] public static i32 Export(i32 n) => Read(n);
    public static void Signal(i32 n, Action<i32> phase) { phase(Read(n)); }
}"#,
    };
    let b = NativeSource {
        name: "Second.ys",
        text: r#"using Yog.Native;
mod Second {
    const i32 Bias = 7;
    private static i32 Adjust(i32 n) => n - Bias;
    public static i32 Read(i32 n) => Adjust(n);
    [Provide("test:second")] public static i32 Export(i32 n) => Read(n);
    public static void Signal(i32 n, Action<i32> phase) { phase(Read(n)); First.Signal(n, phase); }
}"#,
    };
    let c = NativeSource {
        name: "Caller.ys",
        text: r#"mod Caller {
    public static i32 Total(i32 n) => First.Read(n) + Second.Read(n);
    public static void Trace(i32 n, Action<i32> phase) { First.Signal(n, phase); Second.Signal(n, phase); }
}"#,
    };
    let output = lower_project(&[b, c, a]).unwrap_or_else(|e| panic!("{e:#?}"));
    let ordered = lower_project(&[a, b, c]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(output.code, ordered.code);
    assert_eq!(output.exports, ordered.exports);
    let first = &output.providers()["test:first"].symbol;
    let second = &output.providers()["test:second"].symbol;
    assert_ne!(first, second);
    assert_ne!(first, "ys_Export");
    assert_ne!(second, "ys_Export");
    assert!(output.code.contains("pub fn ys_Total("));
    assert!(output.code.contains("pub fn ys_Trace("));

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("yog-native-owner-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("main.rs");
    std::fs::write(
        &path,
        format!(
            r#"{}
fn main() {{
    for n in -2000..=2000 {{
        assert_eq!({first}(n), n + 3);
        assert_eq!({second}(n), n - 7);
        assert_eq!(ys_Total(n), 2*n - 4);
        let mut trace = Vec::new();
        ys_Trace(n, |v| trace.push(v));
        assert_eq!(trace, [n + 3, n - 7, n + 3]);
    }}
}}"#,
            output.code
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
fn refuses_duplicate_owners_and_source_names() {
    let collision = NativeSource {
        name: "Collision.ys",
        text: "mod Alpha { public static i32 Sub(i32 n) => n - 1; }",
    };
    assert!(lower_project(&[collision, A]).is_err());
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

#[test]
fn scalar_provider_layout_preserves_every_numeric_width() {
    use yog_script_build::native::{Scalar, WireType};
    let cases = [
        ("i8", Scalar::I8),
        ("i16", Scalar::I16),
        ("i32", Scalar::I32),
        ("i64", Scalar::I64),
        ("u8", Scalar::U8),
        ("u16", Scalar::U16),
        ("u32", Scalar::U32),
        ("u64", Scalar::U64),
        ("f32", Scalar::F32),
        ("f64", Scalar::F64),
        ("bool", Scalar::Bool),
    ];
    for (name, scalar) in cases {
        let source = format!(
            "using Yog.Native; mod M {{ [Provide(\"test:echo\")] public static {name} Echo({name} value) => value; }}"
        );
        let output = lower_project(&[NativeSource {
            name: "M.ys",
            text: &source,
        }])
        .unwrap_or_else(|e| panic!("{name}: {e:#?}"));
        let provider = &output.providers()["test:echo"];
        assert_eq!(provider.parameters[0].ty, WireType::Scalar(scalar));
        assert_eq!(provider.reply, WireType::Scalar(scalar));
        assert_eq!(provider.reply.to_string(), name);
    }
    for (name, scalar) in cases {
        let source = format!(
            "using Yog.Native; mod M {{ [Provide(\"test:array\")] public static {name}[] Echo({name}[] value) => value; }}"
        );
        let output = lower_project(&[NativeSource {
            name: "M.ys",
            text: &source,
        }])
        .unwrap_or_else(|e| panic!("{name}[]: {e:#?}"));
        let provider = &output.providers()["test:array"];
        assert_eq!(provider.parameters[0].ty, WireType::Array(scalar));
        assert_eq!(provider.reply, WireType::Array(scalar));
    }
    for (name, scalar) in cases {
        let source = format!(
            "using Yog.Native; mod M {{ [Provide(\"test:optional\")] public static {name}? Echo({name}? value) => value; }}"
        );
        let output = lower_project(&[NativeSource {
            name: "M.ys",
            text: &source,
        }])
        .unwrap_or_else(|e| panic!("{name}?: {e:#?}"));
        let provider = &output.providers()["test:optional"];
        assert_eq!(provider.parameters[0].ty, WireType::OptionalScalar(scalar));
        assert_eq!(provider.reply, WireType::OptionalScalar(scalar));
    }
    let mixed = lower_project(&[NativeSource {
        name: "M.ys",
        text: "using Yog.Native; mod M { [Provide(\"test:mixed\")] public static u16 Echo(u16 value, i32[] other) => value; }",
    }]).unwrap();
    assert_eq!(
        mixed.providers()["test:mixed"].reply,
        WireType::Scalar(Scalar::U16)
    );
}
