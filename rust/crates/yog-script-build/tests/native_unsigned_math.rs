//! Unsigned 64-bit arithmetic matches the JVM's long bit representation.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class UnsignedMath {
    public static u64 Add(u64 a, u64 b) => a + b;
    public static u32 AddWord(u32 a, u32 b) => a + b;
    public static u64 Subtract(u64 a, u64 b) => a - b;
    public static u64 Multiply(u64 a, u64 b) => a * b;
    public static u64 Divide(u64 a, u64 b) => a / b;
    public static u64 Remainder(u64 a, u64 b) => a % b;
    public static u64 Compound(u64 a, u64 b) {
        let mut value = a;
        value += b;
        value *= b;
        value -= a;
        return value;
    }
    public static u64 Widen(u32 word) => (u64)word;
    public static u64 FromByte(u8 word) => (u64)word;
    public static u64 FromSigned(i32 word) => (u64)word;
    public static u64 FromLong(i64 word) => (u64)word;
    public static u64 Saturate(u64 a, u64 b) {
        let limit = 18446744073709551615u64;
        if (b > limit - a) { return limit; }
        return a + b;
    }
}
"#;

#[test]
fn unsigned_math_native_matches_wrapping_and_saturating_reference() {
    let code = lower("UnsignedMath.ys", SOURCE)
        .unwrap_or_else(|error| panic!("{error:#?}"))
        .code;
    let root = std::env::temp_dir().join(format!("yog-unsigned-math-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn compare(a: u64,b: u64) {{
    assert_eq!(YsUnsignedMath::ys_Add(a,b),a.wrapping_add(b));
    assert_eq!(YsUnsignedMath::ys_AddWord(a as u32,b as u32),(a as u32).wrapping_add(b as u32));
    assert_eq!(YsUnsignedMath::ys_Subtract(a,b),a.wrapping_sub(b));
    assert_eq!(YsUnsignedMath::ys_Multiply(a,b),a.wrapping_mul(b));
    if b != 0 {{
        assert_eq!(YsUnsignedMath::ys_Divide(a,b),a/b);
        assert_eq!(YsUnsignedMath::ys_Remainder(a,b),a%b);
    }}
    assert_eq!(YsUnsignedMath::ys_Compound(a,b),a.wrapping_add(b).wrapping_mul(b).wrapping_sub(a));
    assert_eq!(YsUnsignedMath::ys_Widen(a as u32),u64::from(a as u32));
    assert_eq!(YsUnsignedMath::ys_FromByte(a as u8),u64::from(a as u8));
    assert_eq!(YsUnsignedMath::ys_FromSigned(a as i32),(a as i32) as u64);
    assert_eq!(YsUnsignedMath::ys_FromLong(a as i64),a);
    assert_eq!(YsUnsignedMath::ys_Saturate(a,b),a.saturating_add(b));
}}
fn main() {{
    assert!(std::panic::catch_unwind(|| YsUnsignedMath::ys_Divide(1,0)).is_err());
    assert!(std::panic::catch_unwind(|| YsUnsignedMath::ys_Remainder(1,0)).is_err());
    let limits=[0,1,0x7fff_ffff,0x8000_0000,0xffff_ffff,0x1_0000_0000,
        i64::MAX as u64,1u64<<63,u64::MAX-1,u64::MAX];
    for a in limits {{for b in limits {{compare(a,b);}}}}
    let mut random=0x594f475343617374u64;
    for _ in 0..65536 {{
        random=random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        compare(random,random.rotate_left(27));
    }}
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for optimization in ["0", "3"] {
        let exe = root.join(format!(
            "probe-{optimization}{}",
            std::env::consts::EXE_SUFFIX
        ));
        let result = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "-C",
                &format!("opt-level={optimization}"),
            ])
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(exe).status().unwrap().success());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unsigned_math_real_jvm_matches_native_bits() {
    let Some(result) = support::run(
        &[("UnsignedMath.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            class Probe {
                boolean compare(long a,long b) {
                    var expected = Long.compareUnsigned(b,-1L-a)>0 ? -1L : a+b;
                    return t.UnsignedMathScript.UnsignedMath.Add(a,b)==a+b
                        && t.UnsignedMathScript.UnsignedMath.AddWord(a&0xffffffffL,b&0xffffffffL)==((a+b)&0xffffffffL)
                        && t.UnsignedMathScript.UnsignedMath.Subtract(a,b)==a-b
                        && t.UnsignedMathScript.UnsignedMath.Multiply(a,b)==a*b
                        && (b==0 || (t.UnsignedMathScript.UnsignedMath.Divide(a,b)==Long.divideUnsigned(a,b)
                                 && t.UnsignedMathScript.UnsignedMath.Remainder(a,b)==Long.remainderUnsigned(a,b)))
                        && t.UnsignedMathScript.UnsignedMath.Compound(a,b)==(a+b)*b-a
                        && t.UnsignedMathScript.UnsignedMath.Widen(a&0xffffffffL)==(a&0xffffffffL)
                        && t.UnsignedMathScript.UnsignedMath.FromByte((int)(a&255))==(a&255)
                        && t.UnsignedMathScript.UnsignedMath.FromSigned((int)a)==(long)(int)a
                        && t.UnsignedMathScript.UnsignedMath.FromLong(a)==a
                        && t.UnsignedMathScript.UnsignedMath.Saturate(a,b)==expected;
                }
            }
            try { t.UnsignedMathScript.UnsignedMath.Divide(1,0); return "zero divide"; }
            catch (ArithmeticException expected) {}
            try { t.UnsignedMathScript.UnsignedMath.Remainder(1,0); return "zero remainder"; }
            catch (ArithmeticException expected) {}
            var probe=new Probe();
            long[] limits={0,1,0x7fffffffL,0x80000000L,0xffffffffL,0x100000000L,
                Long.MAX_VALUE,Long.MIN_VALUE,-2,-1};
            for(long first:limits) for(long second:limits) if(!probe.compare(first,second)) return "boundary";
            long random=0x594f475343617374L;
            for(int i=0;i<65536;i++) {
                random=random*6364136223846793005L+1442695040888963407L;
                if(!probe.compare(random,Long.rotateLeft(random,27)))return "random";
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
fn unsupported_checked_and_compound_unsigned_division_remain_rejected() {
    for source in [
        "public sealed class Bad { public static u64 Add(u64 a,u64 b) => checked(a+b); }",
        "public sealed class Bad { public static u64 Divide(u64 a,u64 b) { let mut value = a; value /= b; return value; } }",
        "public sealed class Bad { public static u64 Remainder(u64 a,u64 b) { let mut value = a; value %= b; return value; } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
