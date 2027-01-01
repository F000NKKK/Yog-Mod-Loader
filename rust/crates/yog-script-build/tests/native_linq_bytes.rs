//! Exact byte storage for simple LINQ terminals, without widening or boxing.
use std::process::Command;
use yog_script_build::native::lower;

const SOURCE: &str = r#"
using System.Linq;
public sealed class ByteQueries {
    public static bool Equal(in u8[] left, in u8[] right) => left.SequenceEqual(in right);
    public static bool EqualList(in List<u8> left, in List<u8> right) => left.SequenceEqual(in right);
    public static bool EqualMixed(in u8[] left, in List<u8> right) => left.SequenceEqual(in right);
    public static i32 Count(in u8[] values) => values.Count();
    public static i64 LongCount(in u8[] values) => values.LongCount();
    public static bool Any(in u8[] values) => values.Any();
    public static i32 CountList(in List<u8> values) => values.Count();
    public static i64 LongCountList(in List<u8> values) => values.LongCount();
    public static bool AnyList(in List<u8> values) => values.Any();
    public static u8[] Copy(in u8[] values) => values.ToArray();
}
"#;

#[test]
fn byte_terminals_borrow_real_flat_storage() {
    let code = lower("ByteQueries.ys", SOURCE).unwrap().code;
    assert!(code.contains("&[u8]"), "{code}");
    assert!(code.contains("(v_left)[..] == (v_right)[..]"), "{code}");
    assert!(!code.contains(".collect"), "{code}");
    let work = std::env::temp_dir().join(format!("yog-native-linq-bytes-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut cases = vec![vec![], vec![0u8], vec![128, 255], (0..=255).collect::<Vec<u8>>()];
    for n in [15,16,17,63,64,65,255,256,257,16384] {{
        let values = (0..n).map(|i| (i * 73) as u8).collect::<Vec<_>>();
        let mut changed = values.clone();
        changed[n-1] ^= 1;
        cases.extend([values, changed]);
    }}
    for left in &cases {{
        assert_eq!(YsByteQueries::ys_Count(left), left.len() as i32);
        assert_eq!(YsByteQueries::ys_LongCount(left), left.len() as i64);
        assert_eq!(YsByteQueries::ys_Any(left), !left.is_empty());
        assert_eq!(YsByteQueries::ys_CountList(left), left.len() as i32);
        assert_eq!(YsByteQueries::ys_LongCountList(left), left.len() as i64);
        assert_eq!(YsByteQueries::ys_AnyList(left), !left.is_empty());
        let mut copy = YsByteQueries::ys_Copy(left);
        assert_eq!(&copy, left);
        if !copy.is_empty() {{ copy[0] ^= 1; assert_ne!(&copy, left); }}
        for right in &cases {{
            assert_eq!(YsByteQueries::ys_Equal(left,right), left == right);
            assert_eq!(YsByteQueries::ys_EqualList(left,right), left == right);
            assert_eq!(YsByteQueries::ys_EqualMixed(left,right), left == right);
        }}
    }}
}}
"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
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
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn byte_views_do_not_gain_unproven_native_storage() {
    let source = "using System.Linq; public sealed class Bad { public static bool Any(in IEnumerable<u8> values) => values.Any(); }";
    assert!(lower("Bad.ys", source).is_err());
}

#[test]
fn byte_windows_keep_storage_and_direction() {
    let source = include_str!("fixtures/native_linq_pipeline/ByteWindows.ys");
    let code = lower("ByteWindows.ys", source).unwrap().code;
    assert!(code.contains("let ys_window = &(v_values)[..]"), "{code}");
    assert!(
        code.contains(".iter().rev().copied().collect::<Vec<_>>()"),
        "{code}"
    );
    assert_eq!(code.matches(".collect::<Vec<_>>()").count(), 1, "{code}");
    assert_eq!(code.matches(".contains(&").count(), 4, "{code}");
    assert_eq!(code.matches(".iter().copied().min()").count(), 3, "{code}");
    assert_eq!(code.matches(".iter().copied().max()").count(), 3, "{code}");
    let work = std::env::temp_dir().join(format!("yog-byte-windows-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/byte_windows_rust_driver.txt")
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn byte_windows_reject_unproven_callbacks_and_interface_storage() {
    for method in [
        "public static i32 Run(in IEnumerable<u8> a) => a.Take(2).Count();",
        "public static i32 Run(in u8[] a) => a.Where(x => true).Count();",
        "public static i32 Run(in u8[] a) => a.Take(2).Count(x => true);",
        "public static i32 Run(in u8[] a) => a.Select(x => 1).Count();",
        "public static i32 Run(in u8[] a) => a.Take(a.Length / 0).Count();",
        "public static u8 Run(in u8[] a) => a.Where(x => true).Min();",
        "public static u8 Run(in IEnumerable<u8> a) => a.Take(2).Max();",
        "public static u8 Run(in u8[] a) => a.Min(x => x);",
        "public static bool Run(in u8[] a) => a.Take(0).Contains(a[0]);",
        "public static bool Run(in IEnumerable<u8> a, u8 needle) => a.Take(2).Contains(needle);",
        "public static u8 Run(in u8[] a) { let mut value = a.FirstOrDefault(); return value ?? 5u8; }",
        "public static u8 Run(in IEnumerable<u8> a) => a.FirstOrDefault() ?? 5u8;",
        "public static u8 Run(in u8[] a) => a.Where(x => true).FirstOrDefault() ?? 5u8;",
    ] {
        let source = format!("using System.Linq; public sealed class Bad {{ {method} }}");
        assert!(lower("Bad.ys", &source).is_err(), "{method}");
    }
}

#[test]
fn byte_dictionary_lookup_preserves_present_zero_and_full_range() {
    let source = r#"using System.Collections.Generic;
        public sealed class ByteDictionary {
            public static u8 Run(bool present, u8 value) {
                let mut values = new Dictionary<i32,u8>();
                if (present) { values[0] = value; }
                return values.TryGetValue(0) ?? 5u8;
            }
        }"#;
    let code = lower("ByteDictionary.ys", source).unwrap().code;
    let work = std::env::temp_dir().join(format!("yog-byte-dictionary-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    for value in 0..=255u8 {{
        assert_eq!(YsByteDictionary::ys_Run(false, value), 5);
        assert_eq!(YsByteDictionary::ys_Run(true, value), value);
    }}
}}"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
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
    std::fs::remove_dir_all(work).unwrap();
}
