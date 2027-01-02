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

#[test]
fn nullable_selection_evaluates_only_the_selected_branch() {
    let source = r#"
public sealed class Selection {
    private i32 _calls;
    public Selection() { _calls = 0; }
    public i32 Count() => _calls;
    public i32? Take(bool present, i32 value) {
        this._calls += 1;
        if (present) { return value; }
        return null;
    }
    public i32? First(bool left, bool right) => Take(left, 5) ?? Take(right, 7);
    public i32? Choose(bool first, bool left, bool right) =>
        first ? Take(left, 5) : Take(right, 7);
}
"#;
    let code = lower_project(&[NativeSource {
        name: "Selection.ys",
        text: source,
    }])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    run_native(
        &code,
        r#"fn main() {
        for left in [false,true] {
            for right in [false,true] {
                let mut s=YsSelection::new();
                assert_eq!(s.ys_First(left,right), if left {Some(5)} else if right {Some(7)} else {None});
                assert_eq!(s.ys_Count(), if left {1} else {2});
                for first in [false,true] {
                    let mut s=YsSelection::new();
                    assert_eq!(s.ys_Choose(first,left,right), if first {left.then_some(5)} else {right.then_some(7)});
                    assert_eq!(s.ys_Count(),1);
                }
            }
        }
    }"#,
        "selection",
    );
    let Some(result) = support::run(
        &[("Selection.ys", source)],
        r#"
        ((java.util.function.Supplier<String>)() -> {
            for (boolean l : new boolean[]{false,true}) for (boolean r : new boolean[]{false,true}) {
                var s=new t.SelectionScript.Selection();
                Integer expected=l ? Integer.valueOf(5) : r ? Integer.valueOf(7) : null;
                if (!java.util.Objects.equals(s.First(l,r),expected) || s.Count()!=(l?1:2)) return "coalesce";
                for (boolean f : new boolean[]{false,true}) {
                    s=new t.SelectionScript.Selection();
                    expected=f ? (l?Integer.valueOf(5):null) : (r?Integer.valueOf(7):null);
                    if (!java.util.Objects.equals(s.Choose(f,l,r),expected) || s.Count()!=1) return "conditional";
                }
            }
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nullable_text_parameters_borrow_owner_and_preserve_null_and_unicode() {
    let source = r#"
mod MaybeText {
    public static i32 Count(string? value) {
        if (value == null) { return -1; }
        return value.Length;
    }
    public static string? Prefix(string? value) {
        if (value == null) { return null; }
        return "P:" + value;
    }
    public static i32 Forward(string? value) => Count(value);
    public static i32 Temporary(string? value) => Count(Prefix(value));
    public static i32 Literal() => Count("a" + "😀");
    public static i32 Absent() => Count(null);
    public static i32 Local(string value) {
        let text = "P:" + value;
        return Count(text);
    }
}"#;
    let code = lower_project(&[NativeSource {
        name: "MaybeText.ys",
        text: source,
    }])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("Option<&str>"));
    assert!(!code.contains(".clone()"));
    run_native(
        &code,
        r#"fn main() {
        for value in [None, Some(""), Some("abc"), Some("😀м\0")] {
            let count = value.map_or(-1, |s| s.encode_utf16().count() as i32);
            assert_eq!(ys_Count(value), count);
            assert_eq!(ys_Forward(value), count);
            assert_eq!(ys_Temporary(value), if count == -1 {-1} else {count + 2});
            assert_eq!(ys_Prefix(value), value.map(|s|format!("P:{s}")));
        }
        assert_eq!(ys_Literal(),3);
        assert_eq!(ys_Absent(),-1);
        assert_eq!(ys_Local("😀"),4);
    }"#,
        "nullable-text",
    );
    let Some(result) = support::run(
        &[("MaybeText.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        for(String value : new String[]{null,"","abc","😀м"+(char)0}) {
            int count = value == null ? -1 : value.length();
            if(t.MaybeTextScript.MaybeText.Count(value) != count || t.MaybeTextScript.MaybeText.Forward(value) != count) return "borrow";
            if(t.MaybeTextScript.MaybeText.Temporary(value) != (count == -1 ? -1 : count+2)) return "temporary";
            if(!java.util.Objects.equals(t.MaybeTextScript.MaybeText.Prefix(value),value==null?null:"P:"+value)) return "prefix";
        }
        if(t.MaybeTextScript.MaybeText.Literal()!=3 || t.MaybeTextScript.MaybeText.Absent()!=-1 || t.MaybeTextScript.MaybeText.Local("😀")!=4) return "literal";
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
