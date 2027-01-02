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

#[test]
fn nullable_scalar_fields_keep_owned_state_and_copy_snapshots() {
    let source = r#"public sealed class OptionalState {
        private u64? _last = null;
        private f32? _ratio = null;
        private bool? _enabled = null;
        public void Set(u64 age, f32 ratio, bool enabled) {
            _last = age; this._ratio = ratio; _enabled = enabled;
        }
        public void Replace(u64? age) { this._last = age; }
        public void Clear() { _last = null; _ratio = null; _enabled = null; }
        public readonly u64 Age(u64 fallback) => _last ?? fallback;
        public readonly f32 Ratio(f32 fallback) => _ratio ?? fallback;
        public readonly bool Enabled(bool fallback) => _enabled ?? fallback;
        public readonly bool HasAge() => _last != null;
        public readonly u64? Snapshot() => _last;
        public readonly u64 Narrow(u64 fallback) {
            if (_last != null) { return _last; }
            return fallback;
        }
        public u64 SaveThenClear(u64 fallback) {
            let previous = _last;
            _last = null;
            if (previous != null) { return previous; }
            return fallback;
        }
    }"#;
    let checked = yog_script_analyze::check("OptionalState.ys", source);
    assert!(checked.problems.is_empty(), "{:?}", checked.problems);
    let code = lower("OptionalState.ys", source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("f__last: Option<u64>"), "{code}");
    run_native(
        &code,
        r#"fn main() {
        let mut m = YsOptionalState::new();
        assert!(!m.ys_HasAge());
        assert_eq!(m.ys_Age(9),9);
        assert!(m.ys_Enabled(true));
        m.ys_Set(u64::MAX, -0.0, false);
        assert_eq!(m.ys_Snapshot(),Some(u64::MAX));
        assert_eq!(m.ys_Narrow(7),u64::MAX);
        assert_eq!(m.ys_Ratio(7.0).to_bits(),(-0.0f32).to_bits());
        assert!(!m.ys_Enabled(true));
        assert_eq!(m.ys_SaveThenClear(7),u64::MAX);
        assert!(!m.ys_HasAge());
        m.ys_Replace(Some(0));
        assert_eq!(m.ys_Age(7),0);
        m.ys_Replace(None);
        assert_eq!(m.ys_Age(7),7);
        m.ys_Clear();
        assert!(m.ys_Enabled(true));
    }"#,
        "nullable-fields",
        false,
    );
    let Some(result) = support::run(
        &[("OptionalState.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var m = new t.OptionalStateScript.OptionalState();
        if (m.HasAge() || m.Age(9L) != 9L || !m.Enabled(true)) return "FAIL";
        m.Set(-1L,-0.0f,false);
        if (m.Snapshot() != -1L || m.Narrow(7L) != -1L || Float.floatToRawIntBits(m.Ratio(7.0f)) != 0x80000000 || m.Enabled(true)) return "FAIL";
        if (m.SaveThenClear(7L) != -1L || m.HasAge()) return "FAIL";
        m.Replace(0L);
        if (m.Age(7L) != 0L) return "FAIL";
        m.Replace(null);
        if (m.Age(7L) != 7L) return "FAIL";
        m.Clear();
        return m.Enabled(true) ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_scalar_constructor_and_readonly_fields_match_jvm() {
    let source = r#"public sealed class OptionalConstructed {
        private readonly i32? _value;
        private readonly i32? _initial = 7;
        public OptionalConstructed(i32? value) { _value = value; }
        public readonly i32? Get() => _value;
        public readonly i32 Fallback(i32 other) => _value ?? other;
        public readonly i32? Initial() => _initial;
        public static i32? Create(i32? value) {
            let item = new OptionalConstructed(value);
            return item.Get();
        }
        public static i32? Empty() {
            let item = new OptionalConstructed(null);
            return item.Get();
        }
        public static i32? Zero() {
            let item = new OptionalConstructed(0);
            return item.Get();
        }
    }"#;
    let code = lower("OptionalConstructed.ys", source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    run_native(
        &code,
        r#"fn main() {
        for v in [None, Some(i32::MIN), Some(0), Some(i32::MAX)] {
            let item = YsOptionalConstructed::new(v);
            assert_eq!(item.ys_Get(),v);
            assert_eq!(item.ys_Fallback(-7),v.unwrap_or(-7));
            assert_eq!(item.ys_Initial(),Some(7));
            assert_eq!(YsOptionalConstructed::ys_Create(v),v);
        }
        assert_eq!(YsOptionalConstructed::ys_Empty(),None);
        assert_eq!(YsOptionalConstructed::ys_Zero(),Some(0));
    }"#,
        "nullable-constructor",
        false,
    );
    let Some(result) = support::run(
        &[("OptionalConstructed.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        for (Integer v : new Integer[]{null,Integer.MIN_VALUE,0,Integer.MAX_VALUE}) {
            var item = new t.OptionalConstructedScript.OptionalConstructed(v);
            if (!java.util.Objects.equals(item.Get(),v) || item.Fallback(-7) != (v == null ? -7 : v) || item.Initial() != 7 || !java.util.Objects.equals(t.OptionalConstructedScript.OptionalConstructed.Create(v),v)) return "FAIL";
        }
        return t.OptionalConstructedScript.OptionalConstructed.Empty() == null && t.OptionalConstructedScript.OptionalConstructed.Zero() == 0 ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_scalar_field_matrix_covers_every_primitive_storage_layout() {
    // All eleven scalar layouts, with independently chosen signed/unsigned
    // extrema and zero. The same authored class is run on real JVM and Rust.
    let cases = [
        ("i8", "i8::MIN", "(byte)-128", "0i8", "(byte)0"),
        ("i16", "i16::MIN", "(short)-32768", "0i16", "(short)0"),
        ("i32", "i32::MIN", "Integer.MIN_VALUE", "0i32", "0"),
        ("i64", "i64::MIN", "Long.MIN_VALUE", "0i64", "0L"),
        ("u8", "u8::MAX", "255", "0u8", "0"),
        ("u16", "u16::MAX", "65535", "0u16", "0"),
        ("u32", "u32::MAX", "0xffffffffL", "0u32", "0L"),
        ("u64", "u64::MAX", "-1L", "0u64", "0L"),
        (
            "f32",
            "f32::INFINITY",
            "Float.POSITIVE_INFINITY",
            "0f32",
            "0f",
        ),
        (
            "f64",
            "f64::NEG_INFINITY",
            "Double.NEGATIVE_INFINITY",
            "0f64",
            "0d",
        ),
        ("bool", "true", "true", "false", "false"),
    ];
    let mut source = String::from("public sealed class FieldMatrix {");
    let mut native = String::from("fn main() { let mut m = YsFieldMatrix::new();");
    let mut java = String::from(
        "((java.util.function.Supplier<String>) () -> { var m = new t.FieldMatrixScript.FieldMatrix();",
    );
    for (ty, rv, jv, rz, jz) in cases {
        let suffix = format!("{}{}", ty[..1].to_ascii_uppercase(), &ty[1..]);
        source.push_str(&format!(
            "private {ty}? _{ty} = null; public void Set{suffix}({ty}? value) {{ _{ty} = value; }}\n\
            public readonly {ty}? Get{suffix}() => _{ty}; public readonly {ty} Fallback{suffix}({ty} value) => _{ty} ?? value;"
        ));
        native.push_str(&format!(
            "assert_eq!(m.ys_Get{suffix}(),None); assert_eq!(m.ys_Fallback{suffix}({rv}),{rv});\n\
             for v in [{rv},{rz}] {{ m.ys_Set{suffix}(Some(v)); assert_eq!(m.ys_Get{suffix}(),Some(v)); }}\n\
             m.ys_Set{suffix}(None); assert_eq!(m.ys_Get{suffix}(),None);"
        ));
        java.push_str(&format!(
            "if (m.Get{suffix}()!=null || m.Fallback{suffix}({jv})!={jv}) return \"FAIL {ty} initial\";\n\
            m.Set{suffix}({jv}); if (m.Get{suffix}()!={jv}) return \"FAIL {ty} limit\";\n\
            m.Set{suffix}({jz}); if (m.Get{suffix}()!={jz}) return \"FAIL {ty} zero\";\n\
            m.Set{suffix}(null); if (m.Get{suffix}()!=null) return \"FAIL {ty} clear\";"
        ));
    }
    source.push('}');
    native.push('}');
    java.push_str("return \"PASS\"; }).get()");
    let code = lower("FieldMatrix.ys", &source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    run_native(&code, &native, "field-matrix", false);
    let Some(result) = support::run(&[("FieldMatrix.ys", &source)], &java) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_fields_preserve_readonly_and_exact_type_checks() {
    for source in [
        "public sealed class Bad { private readonly i32? _value = null; public void Set() { _value = 1; } }",
        "public sealed class Bad { private i32? _value = null; public readonly void Set() { _value = 1; } }",
        "public sealed class Bad { private i32? _value = null; public void Set(i64 value) { _value = value; } }",
        "public sealed class Bad { private i32? _value = null; public void Set() { _value += 1; } }",
        "public sealed class Bad { private i32? _value = null; public i32 BadRead() => _value; }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
