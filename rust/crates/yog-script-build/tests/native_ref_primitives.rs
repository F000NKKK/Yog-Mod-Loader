//! Every primitive ref array borrows the original storage, including forwarding.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const TYPES: [(&str, &str, &str, &str); 11] = [
    ("i8", "byte", "n as i8", "(byte)n"),
    ("i16", "short", "n as i16", "(short)n"),
    ("i32", "int", "n as i32", "(int)n"),
    ("i64", "long", "n as i64", "n"),
    ("u8", "int", "n as u8", "(int)(n & 255L)"),
    ("u16", "int", "n as u16", "(int)(n & 65535L)"),
    ("u32", "long", "n as u32", "n & 0xffffffffL"),
    ("u64", "long", "n", "n"),
    (
        "f32",
        "float",
        "f32::from_bits(n as u32)",
        "Float.intBitsToFloat((int)n)",
    ),
    (
        "f64",
        "double",
        "f64::from_bits(n)",
        "Double.longBitsToDouble(n)",
    ),
    ("bool", "boolean", "n & 1 != 0", "(n & 1L) != 0"),
];

fn source() -> String {
    let methods = TYPES
        .map(|(ty, _, _, _)| {
            format!(
                "public readonly {ty} Write{ty}(ref {ty}[] values, {ty} next) {{
            let previous = values[1];
            Replace{ty}(ref values, next);
            return previous;
        }}
        private readonly void Replace{ty}(ref {ty}[] values, {ty} next) {{ values[1] = next; }}"
            )
        })
        .join("\n");
    format!("public sealed class PrimitiveLoans {{ {methods} }}")
}

#[test]
fn every_primitive_ref_array_writes_in_place_without_copying() {
    let source = source();
    let code = lower("PrimitiveLoans.ys", &source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let checks = TYPES
        .map(|(ty, _, rust, _)| {
            assert!(code.contains(&format!("&mut [{ty}]")), "{code}");
            let bits = if matches!(ty, "f32" | "f64") {
                ".to_bits()"
            } else {
                ""
            };
            format!(
                r#"
        {{
            let next={rust};
            let mut array=[next, next, next];
            let pointer=array.as_ptr();
            let n=!n;
            let replacement={rust};
            let previous=loans.ys_Write{ty}(&mut array,replacement);
            assert_eq!(pointer,array.as_ptr());
            assert_eq!(previous{bits},next{bits});
            assert_eq!(array[0]{bits},next{bits});
            assert_eq!(array[1]{bits},replacement{bits});
            assert_eq!(array[2]{bits},next{bits});
        }}"#
            )
        })
        .join("\n");
    assert!(
        !code.contains(".clone()") && !code.contains(".to_vec()") && !code.contains("Box<"),
        "{code}"
    );
    let root = std::env::temp_dir().join(format!("yog-primitive-loans-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let loans=YsPrimitiveLoans::new();
    let mut random=0x594f475343617374u64;
    let edge=[0,1,u64::MAX,1<<63,0x7ff0000000000000,0x7ff800000000003a,0x7fc00035,0x80000000];
    for i in 0..65536usize {{
        random=random.wrapping_mul(6364136223846793005).wrapping_add(1);
        let n=edge.get(i).copied().unwrap_or(random);
        {checks}
    }}
}}"#
        ),
    )
    .unwrap();
    for flags in [&[][..], &["-O"][..]] {
        let output = root.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(output).status().unwrap().success());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn every_primitive_ref_array_matches_the_real_jvm() {
    let source = source();
    let checks = TYPES.map(|(ty, java_type, _, java)| {
        let equals = |a: &str, b: &str| match ty {
            "f32" => format!("Float.floatToRawIntBits({a})==Float.floatToRawIntBits({b})"),
            "f64" => format!("Double.doubleToRawLongBits({a})==Double.doubleToRawLongBits({b})"),
            _ => format!("{a}=={b}"),
        };
        let previous = equals("previous", "next");
        let first = equals("array[0]", "next");
        let replaced = equals("array[1]", "replacement");
        let last = equals("array[2]", "next");
        format!(r#"
        {{
            long n=word;
            {java_type} next={java};
            var array=new {java_type}[]{{next,next,next}};
            n=~n;
            {java_type} replacement={java};
            var cell=new dev.yog.script.Ref<>(array);
            var previous=loans.Write{ty}(cell,replacement);
            if(cell.value!=array || !({previous}) || !({first}) || !({replaced}) || !({last})) return "{ty}";
        }}"#)
    }).join("\n");
    let driver = format!(
        r#"((java.util.function.Supplier<String>) () -> {{
        var loans=new t.PrimitiveLoansScript.PrimitiveLoans();
        long random=0x594f475343617374L;
        long[] edge={{0,1,-1,Long.MIN_VALUE,0x7ff0000000000000L,0x7ff800000000003aL,0x7fc00035L,0x80000000L}};
        for(int i=0;i<65536;i++) {{
            random=random*6364136223846793005L+1L;
            long word=i<edge.length?edge[i]:random;
            {checks}
        }}
        return "PASS";
    }}).get()"#
    );
    let Some(result) = support::run(&[("PrimitiveLoans.ys", &source)], &driver) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn widened_primitive_loans_do_not_relax_ownership() {
    for source in [
        "public sealed class Bad { public void Run(ref u16[][] values) { values[0][0] = 1u16; } }",
        "public sealed class Bad { public void Run(ref i16[] values) { values = new i16[3]; } }",
        "public sealed class Bad { public u64[] Run(ref u64[] values) => values; }",
        "public sealed class Bad { public void Run(in u32[] values) { values[0] = 1u32; } }",
        "public sealed class Bad { public void Touch(ref u16[] a, in u16[] b) { a[0] = b[0]; } public void Run(ref u16[] values) { Touch(ref values, in values); } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
