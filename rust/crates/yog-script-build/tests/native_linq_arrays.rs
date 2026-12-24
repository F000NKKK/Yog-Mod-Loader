//! The native generator consumes the same proven query plan as the JVM.
use yog_script_build::native::lower;

const SOURCE: &str = r#"
using System.Linq;
public sealed class Queries {
    public static bool Equal(in i32[] left, in i32[] right) => left.SequenceEqual(in right);
    public static bool EqualBoolean(in bool[] left, in bool[] right) => left.SequenceEqual(in right);
    public static bool EqualFloating(in f64[] left, in f64[] right) => left.SequenceEqual(in right);
    public static i32 Count(in i32[] values) => values.Count();
    public static bool Any(in i32[] values) => values.Any();
    public static i32[] Copy(in i32[] values) => values.ToArray();
}
"#;

#[test]
fn native_primitive_linq_matches_direct_array_semantics() {
    let code = lower("Queries.ys", SOURCE).unwrap().code;
    assert!(code.contains("(v_left)[..] == (v_right)[..]"), "{code}");
    assert!(!code.contains(".collect"));
    let work = std::env::temp_dir().join(format!("yog-native-linq-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut cases: Vec<Vec<i32>> = vec![vec![], vec![0], vec![i32::MIN, 0, i32::MAX]];
    for n in [15, 16, 17, 127, 128, 129, 16384] {{
        let values = (0..n).map(|i| (i as i32).wrapping_mul(789221)).collect::<Vec<_>>();
        let mut changed = values.clone();
        changed[n-1] ^= 1;
        cases.extend([values, changed]);
    }}
    for left in &cases {{
        let mut copy = YsQueries::ys_Copy(left);
        assert_eq!(&copy, left);
        if !copy.is_empty() {{ copy[0] ^= 1; assert_ne!(&copy, left); }}
        assert_eq!(YsQueries::ys_Count(left), left.len() as i32);
        assert_eq!(YsQueries::ys_Any(left), !left.is_empty());
        for right in &cases {{ assert_eq!(YsQueries::ys_Equal(left, right), left == right); }}
    }}
    let floating = [vec![], vec![f64::NAN], vec![f64::from_bits(0x7ff0000000000001)], vec![-0.0], vec![0.0], vec![f64::INFINITY], vec![f64::NEG_INFINITY]];
    for left in &floating {{ for right in &floating {{
        let equal = left.len() == right.len() && left.iter().zip(right).all(|(a,b)| a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan());
        assert_eq!(YsQueries::ys_EqualFloating(left, right), equal);
    }} }}
    for left in [&[][..], &[true][..], &[false, true][..]] {{
        for right in [&[][..], &[true][..], &[false, true][..]] {{
            assert_eq!(YsQueries::ys_EqualBoolean(left, right), left == right);
        }}
    }}
}}
"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let build = std::process::Command::new(rustc)
        .args(["--edition=2024", "-D", "warnings", "-O"])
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
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn native_user_extension_is_not_silently_substituted() {
    let source = r#"public static class Enumerable {
        public static i32 Count<T>(this in T[] values) => 77;
    } public sealed class Queries {
        public static i32 Count(in i32[] values) => values.Count();
    }"#;
    assert!(lower("Queries.ys", source).is_err());
}
