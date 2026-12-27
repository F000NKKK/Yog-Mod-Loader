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
