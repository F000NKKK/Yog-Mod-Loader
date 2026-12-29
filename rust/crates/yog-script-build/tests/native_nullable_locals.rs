mod support;

use std::process::Command;
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_collections/NullableLocals.ys");

#[test]
fn nullable_locals_match_native_rust_without_repeating_lookups() {
    let code = lower("NullableLocals.ys", SOURCE)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains(".expect(\"checked non-null scalar\")"));
    assert!(code.contains("let v_alias = v_value;"));
    let saved = code
        .split("fn ys_Saved")
        .nth(1)
        .unwrap()
        .split("fn ys_Repeated")
        .next()
        .unwrap();
    assert_eq!(saved.matches(".filter(").count(), 1);
    run_native(
        &code,
        include_str!("fixtures/native_collections/nullable-locals-driver.rs.txt"),
        "parity",
        false,
    );
}

fn run_native(code: &str, driver: &str, label: &str, optimized_only: bool) {
    let dir = std::env::temp_dir().join(format!(
        "yog-nullable-locals-{label}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    std::fs::write(&input, format!("{code}\n{driver}")).unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        if optimized_only && flags.is_empty() {
            continue;
        }
        let output = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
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
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nullable_binding_restores_outer_value_after_nested_shadowing_on_both_backends() {
    let source = r#"using System.Linq; public sealed class Shadow {
        public readonly i32 Run(in i32[] array) {
            let item = array.FirstOrDefault();
            let mut result = 0;
            { let item = item ?? 7; result += item; }
            foreach (let item in array) { result += item; }
            for (let mut item = 0; item < 2; item += 1) { result += item; }
            result += array.Count(item => item > 0);
            return result + (item ?? 9);
        }
    }"#;
    let checked = yog_script_analyze::check("Shadow.ys", source);
    assert!(checked.problems.is_empty(), "{:?}", checked.problems);
    let java = yog_script_java::compile("Shadow.ys", source, &checked, "t")
        .unwrap()
        .source;
    assert!(!java.contains("dev.yog.script.Ref<"), "{java}");
    assert!(java.contains("$ysLocal"), "{java}");
    let code = lower("Shadow.ys", source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    run_native(
        &code,
        "fn main() { let s=YsShadow::new(); assert_eq!(s.ys_Run(&[]),17); assert_eq!(s.ys_Run(&[2,3]),12); }",
        "shadow",
        false,
    );
    let Some(result) = support::run(
        &[("Shadow.ys", source)],
        "new t.ShadowScript.Shadow().Run(new int[0]) + \",\" + new t.ShadowScript.Shadow().Run(new int[]{2,3})",
    ) else {
        return;
    };
    assert_eq!(result, "17,12");
}

#[test]
#[ignore = "local release comparison of two generated queries"]
fn local_nullable_reuse_cost() {
    let code = lower("NullableLocals.ys", SOURCE).unwrap().code;
    run_native(
        &code,
        include_str!("fixtures/native_collections/nullable-locals-bench.rs.txt"),
        "bench",
        true,
    );
}

#[test]
fn nullable_locals_match_real_jvm() {
    let Some(result) = support::run(
        &[("NullableLocals.ys", SOURCE)],
        include_str!("fixtures/native_collections/nullable-locals-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn native_nullable_copy_locals_and_dictionary_values_can_return_by_value() {
    let source = r#"using System.Linq; using System.Collections.Generic;
        public sealed class CopyReturns {
            public readonly i32? First(in i32[] a) {
                let value = a.FirstOrDefault();
                return value;
            }
            public static i32? Find(bool present) {
                let mut d = new Dictionary<i32,i32>();
                if (present) { d[0] = 0; }
                return d.TryGetValue(0);
            }
        }"#;
    let code = lower("CopyReturns.ys", source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    run_native(
        &code,
        "fn main() { let m=YsCopyReturns::new(); assert_eq!(m.ys_First(&[]),None); assert_eq!(m.ys_First(&[0]),Some(0)); assert_eq!(YsCopyReturns::ys_Find(false),None); assert_eq!(YsCopyReturns::ys_Find(true),Some(0)); }",
        "copy-returns",
        false,
    );
}

#[test]
fn native_nullable_scalars_do_not_extend_mutable_storage_or_borrowed_abi() {
    for body in [
        "public readonly i32 Run(in i32[] a) { let mut value = a.FirstOrDefault(); return value ?? 1; }",
        "public readonly i32 Run(in i32[] a) { let value = a.FirstOrDefault(); return value; }",
        "public readonly i32 Run(ref i32? value) => value ?? 0;",
        "public readonly i32 Run(in i32[] a) { let value = a.FirstOrDefault(x => x / 0 > 0); return value ?? 1; }",
    ] {
        let source = format!("using System.Linq; public sealed class Bad {{ {body} }}");
        assert!(lower("Bad.ys", &source).is_err(), "{source}");
    }
}

#[test]
fn readonly_instance_methods_accept_owned_nullable_scalar_parameters() {
    let source =
        "public sealed class OptionalValue { public readonly i32 Run(i32? value) => value ?? 7; }";
    let code = lower("OptionalValue.ys", source).unwrap().code;
    run_native(
        &code,
        "fn main() { let m=YsOptionalValue::new(); assert_eq!(m.ys_Run(None),7); assert_eq!(m.ys_Run(Some(0)),0); assert_eq!(m.ys_Run(Some(i32::MIN)),i32::MIN); }",
        "instance-parameter",
        false,
    );
    let Some(result) = support::run(
        &[("OptionalValue.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> { var m = new t.OptionalValueScript.OptionalValue(); return m.Run(null) == 7 && m.Run(0) == 0 && m.Run(Integer.MIN_VALUE) == Integer.MIN_VALUE ? "PASS" : "FAIL"; }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
