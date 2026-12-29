mod support;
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
    run_native(
        &output.code,
        include_str!("fixtures/native_nullable_returns/driver.rs.txt"),
        "scalar",
    );
}

fn run_native(code: &str, driver: &str, label: &str) {
    let dir = std::env::temp_dir().join(format!(
        "yog-nullable-returns-{label}-{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    fs::write(&source, format!("{code}\n{driver}")).unwrap();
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
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nullable_linq_returns_match_native_and_jvm_without_losing_zero() {
    let source = r#"
using System.Linq;
public sealed class OptionalQueries {
    public static u8? ByteFirst(in u8[] values) => values.FirstOrDefault();
    public static i32? First(in i32[] values) => values.FirstOrDefault();
    public static i32? Last(in i32[] values) => values.LastOrDefault();
    public static i32? Single(in i32[] values) => values.SingleOrDefault();
    public static i32? At(in i32[] values, i32 index) => values.ElementAtOrDefault(index);
}
"#;
    let code = lower_project(&[NativeSource {
        name: "OptionalQueries.ys",
        text: source,
    }])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    run_native(
        &code,
        r#"fn main() {
        use YsOptionalQueries as Q;
        assert_eq!(Q::ys_ByteFirst(&[]),None);
        assert_eq!(Q::ys_ByteFirst(&[0,255]),Some(0));
        assert_eq!(Q::ys_ByteFirst(&[255]),Some(255));
        assert_eq!(Q::ys_First(&[]),None);
        assert_eq!(Q::ys_First(&[i32::MIN,0]),Some(i32::MIN));
        assert_eq!(Q::ys_Last(&[]),None);
        assert_eq!(Q::ys_Last(&[9,0]),Some(0));
        assert_eq!(Q::ys_Single(&[]),None);
        assert_eq!(Q::ys_Single(&[0]),Some(0));
        assert!(std::panic::catch_unwind(||Q::ys_Single(&[0,1])).is_err());
        assert_eq!(Q::ys_At(&[0,42],0),Some(0));
        assert_eq!(Q::ys_At(&[0,42],1),Some(42));
        for index in [i32::MIN,-1,2,i32::MAX] {
            assert_eq!(Q::ys_At(&[0,42],index),None);
        }
    }"#,
        "linq",
    );
    let Some(result) = support::run(
        &[("OptionalQueries.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        if(t.OptionalQueriesScript.OptionalQueries.ByteFirst(new int[0])!=null) return "byte missing";
        if(t.OptionalQueriesScript.OptionalQueries.ByteFirst(new int[]{0,255})!=0 || t.OptionalQueriesScript.OptionalQueries.ByteFirst(new int[]{255})!=255) return "byte value";
        if(t.OptionalQueriesScript.OptionalQueries.First(new int[0])!=null || t.OptionalQueriesScript.OptionalQueries.First(new int[]{Integer.MIN_VALUE,0})!=Integer.MIN_VALUE) return "first";
        if(t.OptionalQueriesScript.OptionalQueries.Last(new int[0])!=null || t.OptionalQueriesScript.OptionalQueries.Last(new int[]{9,0})!=0) return "last";
        if(t.OptionalQueriesScript.OptionalQueries.Single(new int[0])!=null || t.OptionalQueriesScript.OptionalQueries.Single(new int[]{0})!=0) return "single";
        try { t.OptionalQueriesScript.OptionalQueries.Single(new int[]{0,1}); return "multiple"; } catch(IllegalStateException expected) {}
        if(t.OptionalQueriesScript.OptionalQueries.At(new int[]{0,42},0)!=0 || t.OptionalQueriesScript.OptionalQueries.At(new int[]{0,42},1)!=42) return "index";
        for(int i:new int[]{Integer.MIN_VALUE,-1,2,Integer.MAX_VALUE}) if(t.OptionalQueriesScript.OptionalQueries.At(new int[]{0,42},i)!=null)return "invalid";
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_scalar_parameters_are_checked_lexically() {
    let source = r#"
using Yog.Native;
mod Maybe {
    [Provide("test:nullable")] public static i32? Echo(i32? value) => value;
    public static i32 Coalesce(i32? value) => value ?? 1;
    public static i32 Narrow(i32? value) {
        if (value != null) { return value; }
        return 7;
    }
}"#;
    let code = lower_project(&[NativeSource {
        name: "Maybe.ys",
        text: source,
    }])
    .unwrap()
    .code;
    run_native(
        &code,
        r#"fn main() {
        assert_eq!(ys_Echo(None), None);
        assert_eq!(ys_Echo(Some(0)), Some(0));
        assert_eq!(ys_Coalesce(None), 1);
        assert_eq!(ys_Coalesce(Some(0)), 0);
        assert_eq!(ys_Narrow(None), 7);
        assert_eq!(ys_Narrow(Some(-1)), -1);
    }"#,
        "parameter",
    );
    assert!(
        lower_project(&[NativeSource {
            name: "Bad.ys",
            text: "public sealed class Bad { public i32? Value; }"
        }])
        .is_err()
    );
}
