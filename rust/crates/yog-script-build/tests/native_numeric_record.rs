//! All fixed-width scalar record fields retain their native carriers and JVM equality.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public record ScalarFields(i8 A, i16 B, i32 C, i64 D, u8 E, u16 F, u32 G, u64 H, f32 I, f64 J, bool K) {
    public readonly u64 LastUnsigned() => H;
}
"#;

#[test]
fn scalar_record_fields_preserve_width_and_float_contract() {
    let code = lower("ScalarFields.ys", SOURCE).unwrap().code;
    let work = std::env::temp_dir().join(format!("yog-scalar-fields-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(&input, format!(r#"{code}
fn main() {{
    let a = YsScalarFields::new(i8::MIN, i16::MIN, i32::MIN, i64::MIN, u8::MAX, u16::MAX, u32::MAX, u64::MAX, f32::from_bits(0x7fc00001), f64::from_bits(0x7ff8000000000001), true);
    let b = YsScalarFields::new(i8::MIN, i16::MIN, i32::MIN, i64::MIN, u8::MAX, u16::MAX, u32::MAX, u64::MAX, f32::from_bits(0xffc00002), f64::from_bits(0xfff8000000000002), true);
    assert_eq!(a.ys_A(), i8::MIN);
    assert_eq!(a.ys_B(), i16::MIN);
    assert_eq!(a.ys_C(), i32::MIN);
    assert_eq!(a.ys_D(), i64::MIN);
    assert_eq!(a.ys_E(), u8::MAX);
    assert_eq!(a.ys_F(), u16::MAX);
    assert_eq!(a.ys_G(), u32::MAX);
    assert_eq!(a.ys_H(), u64::MAX);
    assert_eq!(a.ys_LastUnsigned(), u64::MAX);
    assert_eq!(a.ys_I().to_bits(), 0x7fc00001);
    assert_eq!(a.ys_J().to_bits(), 0x7ff8000000000001);
    assert!(a.ys_K() && a == b);
    let mut keys = std::collections::HashSet::new();
    keys.insert(a);
    assert!(keys.contains(&b));
    let zero = YsScalarFields::new(0,0,0,0,0,0,0,0,0.0,0.0,false);
    let neg = YsScalarFields::new(0,0,0,0,0,0,0,0,0.0,-0.0,false);
    assert!(zero != neg);
    keys.insert(zero);
    assert!(!keys.contains(&neg));
}}"#)).unwrap();
    for flags in [&[][..], &["-O"][..]] {
        let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let built = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn scalar_record_fields_match_actual_jvm() {
    let Some(result) = support::run(
        &[("ScalarFields.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var first = new t.ScalarFieldsScript.ScalarFields(Byte.MIN_VALUE, Short.MIN_VALUE, Integer.MIN_VALUE, Long.MIN_VALUE, 255, 65535, 4294967295L, -1L, Float.intBitsToFloat(0x7fc00001), Double.longBitsToDouble(0x7ff8000000000001L), true);
        var b = new t.ScalarFieldsScript.ScalarFields(Byte.MIN_VALUE, Short.MIN_VALUE, Integer.MIN_VALUE, Long.MIN_VALUE, 255, 65535, 4294967295L, -1L, Float.intBitsToFloat(0xffc00002), Double.longBitsToDouble(0xfff8000000000002L), true);
        if (first.A()!=Byte.MIN_VALUE || first.B()!=Short.MIN_VALUE || first.C()!=Integer.MIN_VALUE || first.D()!=Long.MIN_VALUE) return "signed";
        if (first.E()!=255 || first.F()!=65535 || first.G()!=4294967295L || first.H()!=-1L || first.LastUnsigned()!=-1L) return "unsigned";
        if (Float.floatToRawIntBits(first.I())!=0x7fc00001 || Double.doubleToRawLongBits(first.J())!=0x7ff8000000000001L || !first.K()) return "floating";
        var keys = new java.util.HashSet<t.ScalarFieldsScript.ScalarFields>();
        keys.add(first);
        if (!first.equals(b) || !keys.contains(b)) return "NaN";
        var zero = new t.ScalarFieldsScript.ScalarFields((byte)0, (short)0, 0, 0, 0, 0, 0, 0, 0f, 0.0, false);
        var neg = new t.ScalarFieldsScript.ScalarFields((byte)0, (short)0, 0, 0, 0, 0, 0, 0, 0f, -0.0, false);
        keys.add(zero);
        if (zero.equals(neg) || keys.contains(neg)) return "zero";
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
