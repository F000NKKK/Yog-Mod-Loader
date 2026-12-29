//! Explicit signed integer to binary64 conversion preserves the full width.
mod support;

use std::process::Command;
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class WideCoordinates {
    public static f64 FromInt(i32 value) => (f64)value;
    public static f64 FromLong(i64 value) => (f64)value;
    public static f64 Offset(i32 coordinate, f64 position) => position - (f64)coordinate;
}
"#;

#[test]
fn explicit_wide_casts_match_native_primitive_bits() {
    let output = lower("WideCoordinates.ys", SOURCE).unwrap().code;
    let dir = std::env::temp_dir().join(format!("yog-wide-coordinates-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(&source, format!("{output}\n{}", r#"
fn main() {
    for value in [i32::MIN, -16_777_217, -1, 0, 1, 16_777_217, i32::MAX] {
        assert_eq!(YsWideCoordinates::ys_FromInt(value).to_bits(), (value as f64).to_bits());
        for position in [-0.0, 0.0, 16_777_218.5, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(YsWideCoordinates::ys_Offset(value, position).to_bits(), (position - value as f64).to_bits());
        }
    }
    for value in [i64::MIN, -9_007_199_254_740_993, -1, 0, 1, 9_007_199_254_740_993, i64::MAX] {
        assert_eq!(YsWideCoordinates::ys_FromLong(value).to_bits(), (value as f64).to_bits());
    }
    let mut bits = 1u64;
    for _ in 0..65536 {
        bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1);
        assert_eq!(YsWideCoordinates::ys_FromInt(bits as i32).to_bits(), (bits as i32 as f64).to_bits());
        assert_eq!(YsWideCoordinates::ys_FromLong(bits as i64).to_bits(), (bits as i64 as f64).to_bits());
    }
}
"#)).unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explicit_wide_casts_match_real_jvm() {
    let Some(result) = support::run(
        &[("WideCoordinates.ys", SOURCE)],
        r#"
((java.util.function.Supplier<String>) () -> {
    for (int value : new int[]{Integer.MIN_VALUE,-16777217,-1,0,1,16777217,Integer.MAX_VALUE}) {
        if(Double.doubleToRawLongBits(t.WideCoordinatesScript.WideCoordinates.FromInt(value))!=Double.doubleToRawLongBits((double)value)) return "int";
        for(double position:new double[]{-0.0,0.0,16777218.5,Double.POSITIVE_INFINITY,Double.NEGATIVE_INFINITY})
            if(Double.doubleToRawLongBits(t.WideCoordinatesScript.WideCoordinates.Offset(value,position))!=Double.doubleToRawLongBits(position-(double)value)) return "offset";
    }
    for(long value:new long[]{Long.MIN_VALUE,-9007199254740993L,-1,0,1,9007199254740993L,Long.MAX_VALUE})
        if(Double.doubleToRawLongBits(t.WideCoordinatesScript.WideCoordinates.FromLong(value))!=Double.doubleToRawLongBits((double)value)) return "long";
    long bits=1;
    for(int i=0;i<65536;i++) {
        bits=bits*6364136223846793005L+1;
        if(Double.doubleToRawLongBits(t.WideCoordinatesScript.WideCoordinates.FromInt((int)bits))!=Double.doubleToRawLongBits((double)(int)bits))return "random int";
        if(Double.doubleToRawLongBits(t.WideCoordinatesScript.WideCoordinates.FromLong(bits))!=Double.doubleToRawLongBits((double)bits))return "random long";
    }
    return "PASS";
}).get()
"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
