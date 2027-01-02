//! Callback-free native LINQ uses exact-width storage, like the JVM array plan.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const WIDTHS: [(&str, &str, &str); 5] = [
    ("i8", "I8", "byte"),
    ("i16", "I16", "short"),
    ("u16", "U16", "int"),
    ("u32", "U32", "long"),
    ("u64", "U64", "long"),
];

fn source() -> String {
    let mut source = String::from("using System.Linq; public sealed class WidthQueries {\n");
    for (ty, name, _) in WIDTHS {
        source.push_str(&format!(
            "public static bool Equal{name}(in {ty}[] left, in {ty}[] right) => left.SequenceEqual(in right);\n\
             public static bool Mixed{name}(in {ty}[] left, in List<{ty}> right) => left.SequenceEqual(in right);\n\
             public static i32 Count{name}(in {ty}[] values) => values.Count();\n\
             public static i64 LongCount{name}(in List<{ty}> values) => values.LongCount();\n\
             public static bool Any{name}(in {ty}[] values) => values.Any();\n\
             public static {ty}[] Copy{name}(in {ty}[] values) => values.ToArray();\n"
        ));
    }
    source.push('}');
    source
}

#[test]
fn all_remaining_native_integer_widths_borrow_exact_storage() {
    let code = lower("WidthQueries.ys", &source()).unwrap().code;
    assert_eq!(code.matches("(v_left)[..] == (v_right)[..]").count(), 10);
    assert_eq!(code.matches(".to_vec()").count(), 5);
    assert!(!code.contains(".collect"));
    let root = std::env::temp_dir().join(format!("yog-linq-widths-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    let mut driver = String::from("\nfn main() {\n");
    for (ty, name, _) in WIDTHS {
        driver.push_str(&format!(r#"
        {{
            let mut cases: Vec<Vec<{ty}>> = vec![vec![], vec![0], vec![{ty}::MIN], vec![{ty}::MAX]];
            for size in [1, 15, 16, 17, 63, 64, 65, 255, 256, 257, 16384] {{
                let a = (0..size).map(|i| (i as u64).wrapping_mul(0x9e3779b97f4a7c15) as {ty}).collect::<Vec<_>>();
                let mut b = a.clone();
                b[size - 1] ^= 1;
                cases.extend([a, b]);
            }}
            for a in &cases {{
                assert_eq!(YsWidthQueries::ys_Count{name}(a), a.len() as i32);
                assert_eq!(YsWidthQueries::ys_LongCount{name}(a), a.len() as i64);
                assert_eq!(YsWidthQueries::ys_Any{name}(a), !a.is_empty());
                let mut copy = YsWidthQueries::ys_Copy{name}(a);
                assert_eq!(&copy, a);
                if !copy.is_empty() {{ copy[0] ^= 1; assert_ne!(&copy, a); }}
                for b in &cases {{
                    assert_eq!(YsWidthQueries::ys_Equal{name}(a, b), a == b);
                    assert_eq!(YsWidthQueries::ys_Mixed{name}(a, b), a == b);
                }}
            }}
        }}
        "#));
    }
    driver.push('}');
    fs::write(&input, format!("{code}{driver}")).unwrap();
    for opt in ["0", "3"] {
        let exe = root.join(format!("probe-{opt}{}", std::env::consts::EXE_SUFFIX));
        let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "-C",
                &format!("opt-level={opt}"),
            ])
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(exe).status().unwrap().success());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn same_width_queries_match_real_jvm() {
    let mut expr = String::from("((java.util.function.Supplier<String>) () -> {\n");
    for (_, name, java) in WIDTHS {
        let (min, max) = match name {
            "I8" => ("Byte.MIN_VALUE", "Byte.MAX_VALUE"),
            "I16" => ("Short.MIN_VALUE", "Short.MAX_VALUE"),
            "U16" => ("0", "65535"),
            "U32" => ("0L", "4294967295L"),
            "U64" => ("0L", "-1L"),
            _ => unreachable!(),
        };
        let mask = match name {
            "U16" => " & 65535L",
            "U32" => " & 4294967295L",
            _ => "",
        };
        expr.push_str(&format!(r#"
        {{
            var cases = new java.util.ArrayList<{java}[]>();
            cases.add(new {java}[0]);
            cases.add(new {java}[]{{0}});
            cases.add(new {java}[]{{{min}}});
            cases.add(new {java}[]{{{max}}});
            for (int size : new int[]{{1,15,16,17,63,64,65,255,256,257,16384}}) {{
                var left = new {java}[size];
                for (int i=0; i<size; i++) left[i]=({java})((i*0x9e3779b97f4a7c15L){mask});
                var b=left.clone(); b[size-1]=({java})(b[size-1]^1);
                cases.add(left); cases.add(b);
            }}
            for (var left : cases) {{
                var list = new dev.yog.script.collections.generic.List<>(dev.yog.script.host.Array.AsList(left));
                if (t.WidthQueriesScript.WidthQueries.Count{name}(left)!=left.length ||
                    t.WidthQueriesScript.WidthQueries.LongCount{name}(list)!=left.length ||
                    t.WidthQueriesScript.WidthQueries.Any{name}(left)!=(left.length!=0)) return "cardinality {name}";
                var copy=t.WidthQueriesScript.WidthQueries.Copy{name}(left);
                if (copy==left || !java.util.Arrays.equals(copy,left)) return "copy {name}";
                if (copy.length>0) {{ copy[0]=({java})(copy[0]^1); if (copy[0]==left[0]) return "alias {name}"; }}
                for (var b : cases) {{
                    var other = new dev.yog.script.collections.generic.List<>(dev.yog.script.host.Array.AsList(b));
                    boolean equal=java.util.Arrays.equals(left,b);
                    if (t.WidthQueriesScript.WidthQueries.Equal{name}(left,b)!=equal ||
                        t.WidthQueriesScript.WidthQueries.Mixed{name}(left,other)!=equal) return "equality {name}";
                }}
            }}
        }}
        "#));
    }
    expr.push_str("return \"PASS\"; }).get()");
    let Some(result) = support::run(&[("WidthQueries.ys", &source())], &expr) else {
        return;
    };
    assert_eq!(result, "PASS");
}
