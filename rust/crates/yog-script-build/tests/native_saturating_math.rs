//! SDK saturation uses primitive lowering and the real JVM runtime.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class SaturatingMath {
    public static i32 AddI32(i32 a, i32 b) => Math.SaturatingAdd(a,b);
    public static i64 AddI64(i64 a, i64 b) => Math.SaturatingAdd(a,b);
    public static u32 AddU32(u32 a, u32 b) => Math.SaturatingAdd(a,b);
    public static u64 AddU64(u64 a, u64 b) => Math.SaturatingAdd(a,b);
    public static i32 SubtractI32(i32 a, i32 b) => Math.SaturatingSubtract(a,b);
    public static i64 SubtractI64(i64 a, i64 b) => Math.SaturatingSubtract(a,b);
    public static u32 SubtractU32(u32 a, u32 b) => Math.SaturatingSubtract(a,b);
    public static u64 SubtractU64(u64 a, u64 b) => Math.SaturatingSubtract(a,b);
    public static i32 MultiplyI32(i32 a, i32 b) => Math.SaturatingMultiply(a,b);
    public static i64 MultiplyI64(i64 a, i64 b) => Math.SaturatingMultiply(a,b);
    public static u32 MultiplyU32(u32 a, u32 b) => Math.SaturatingMultiply(a,b);
    public static u64 MultiplyU64(u64 a, u64 b) => Math.SaturatingMultiply(a,b);
}
"#;

#[test]
fn saturating_math_native_matches_primitives_in_debug_and_release() {
    let code = lower("SaturatingMath.ys", SOURCE).unwrap().code;
    let root = std::env::temp_dir().join(format!("yog-saturating-math-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(&input, format!(r#"{code}
fn compare(a:u64,b:u64) {{
    assert_eq!(YsSaturatingMath::ys_AddI32(a as i32,b as i32),(a as i32).saturating_add(b as i32));
    assert_eq!(YsSaturatingMath::ys_AddI64(a as i64,b as i64),(a as i64).saturating_add(b as i64));
    assert_eq!(YsSaturatingMath::ys_AddU32(a as u32,b as u32),(a as u32).saturating_add(b as u32));
    assert_eq!(YsSaturatingMath::ys_AddU64(a as u64,b as u64),(a as u64).saturating_add(b as u64));
    assert_eq!(YsSaturatingMath::ys_SubtractI32(a as i32,b as i32),(a as i32).saturating_sub(b as i32));
    assert_eq!(YsSaturatingMath::ys_SubtractI64(a as i64,b as i64),(a as i64).saturating_sub(b as i64));
    assert_eq!(YsSaturatingMath::ys_SubtractU32(a as u32,b as u32),(a as u32).saturating_sub(b as u32));
    assert_eq!(YsSaturatingMath::ys_SubtractU64(a as u64,b as u64),(a as u64).saturating_sub(b as u64));
    assert_eq!(YsSaturatingMath::ys_MultiplyI32(a as i32,b as i32),(a as i32).saturating_mul(b as i32));
    assert_eq!(YsSaturatingMath::ys_MultiplyI64(a as i64,b as i64),(a as i64).saturating_mul(b as i64));
    assert_eq!(YsSaturatingMath::ys_MultiplyU32(a as u32,b as u32),(a as u32).saturating_mul(b as u32));
    assert_eq!(YsSaturatingMath::ys_MultiplyU64(a as u64,b as u64),(a as u64).saturating_mul(b as u64));
}}
fn main() {{
    let limits=[0,1,2,0x7fff_fffe,0x7fff_ffff,0x8000_0000,0x8000_0001,0xffff_fffe,0xffff_ffff,0x1_0000_0000,i64::MAX as u64,1u64<<63,(1u64<<63)+1,u64::MAX-1,u64::MAX];
    for a in limits {{for b in limits {{compare(a,b);}}}}
    let mut random=0x594f475343617374u64;
    for _ in 0..65536 {{
        random=random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        compare(random,random.rotate_left(27));
    }}
}}
"#)).unwrap();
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
fn saturating_math_real_jvm_matches_unbounded_reference() {
    let Some(result) = support::run(
        &[("SaturatingMath.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            class Probe {
                java.math.BigInteger n(long a, int bits, boolean unsigned) {
                    if (bits==32) return java.math.BigInteger.valueOf(unsigned ? a & 0xffffffffL : (int)a);
                    return unsigned ? new java.math.BigInteger(Long.toUnsignedString(a)) : java.math.BigInteger.valueOf(a);
                }
                long clamp(java.math.BigInteger x,int bits,boolean unsigned) {
                    var top=java.math.BigInteger.ONE.shiftLeft(unsigned ? bits : bits-1);
                    var lo=unsigned ? java.math.BigInteger.ZERO : top.negate();
                    var hi=top.subtract(java.math.BigInteger.ONE);
                    return x.max(lo).min(hi).longValue();
                }
                boolean compare(long a,long b) {
                    for(int bits:new int[]{32,64}) for(boolean unsigned:new boolean[]{false,true}) {
                        var x=n(a,bits,unsigned);
                        var y=n(b,bits,unsigned);
                        long add=clamp(x.add(y),bits,unsigned);
                        long sub=clamp(x.subtract(y),bits,unsigned);
                        long mul=clamp(x.multiply(y),bits,unsigned);
                        if(bits==32 && !unsigned) {
                            if(t.SaturatingMathScript.SaturatingMath.AddI32((int)a,(int)b)!=add
                                || t.SaturatingMathScript.SaturatingMath.SubtractI32((int)a,(int)b)!=sub
                                || t.SaturatingMathScript.SaturatingMath.MultiplyI32((int)a,(int)b)!=mul) return false;
                        } else if(bits==32) {
                            if(t.SaturatingMathScript.SaturatingMath.AddU32(a&0xffffffffL,b&0xffffffffL)!=add
                                || t.SaturatingMathScript.SaturatingMath.SubtractU32(a&0xffffffffL,b&0xffffffffL)!=sub
                                || t.SaturatingMathScript.SaturatingMath.MultiplyU32(a&0xffffffffL,b&0xffffffffL)!=mul) return false;
                        } else if(!unsigned) {
                            if(t.SaturatingMathScript.SaturatingMath.AddI64(a,b)!=add
                                || t.SaturatingMathScript.SaturatingMath.SubtractI64(a,b)!=sub
                                || t.SaturatingMathScript.SaturatingMath.MultiplyI64(a,b)!=mul) return false;
                        } else {
                            if(t.SaturatingMathScript.SaturatingMath.AddU64(a,b)!=add
                                || t.SaturatingMathScript.SaturatingMath.SubtractU64(a,b)!=sub
                                || t.SaturatingMathScript.SaturatingMath.MultiplyU64(a,b)!=mul) return false;
                        }
                    }
                    return true;
                }
            }
            var probe=new Probe();
            long[] limits={0,1,2,0x7ffffffeL,0x7fffffffL,0x80000000L,0x80000001L,0xfffffffeL,0xffffffffL,0x100000000L,Long.MAX_VALUE,Long.MIN_VALUE,Long.MIN_VALUE+1,-2,-1};
            for(long first:limits) for(long second:limits) if(!probe.compare(first,second))return "boundary "+first+" "+second;
            long random=0x594f475343617374L;
            for(int i=0;i<65536;i++) {
                random=random*6364136223846793005L+1442695040888963407L;
                if(!probe.compare(random,Long.rotateLeft(random,27)))return "random "+i;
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
fn jvm_overload_names_use_actual_primitive_carriers() {
    const OVERLOADS: &str = r#"
public sealed class Carriers {
    public static i32 Pick(i64 value) => value == 1i64 ? 1 : 0;
    public static i32 Pick(u32 value) => value == 1u32 ? 2 : 0;
    public static i32 Pick(u64 value) => value == 1u64 ? 3 : 0;
    public static i32 Pick(i32 value) => value == 1i32 ? 4 : 0;
    public static i32 Pick(u8 value) => value == 1u8 ? 5 : 0;
    public static i32 Test() => Pick(1i64)*10000 + Pick(1u32)*1000 + Pick(1u64)*100 + Pick(1i32)*10 + Pick(1u8);
}
"#;
    let Some(result) = support::run(
        &[("Carriers.ys", OVERLOADS)],
        "t.CarriersScript.Carriers.Test()",
    ) else {
        return;
    };
    assert_eq!(result, "12345");
}

#[test]
fn reflected_math_preserves_signed_and_unsigned_overloads() {
    let Some(result) = support::run(
        &[],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var math = dev.yog.script.Type.Of(dev.yog.script.Math.class);
            Class<?>[] classes = {
                dev.yog.script.host.Int32.class, dev.yog.script.host.Int64.class,
                dev.yog.script.host.UInt32.class, dev.yog.script.host.UInt64.class
            };
            Object[] max = {Integer.MAX_VALUE, Long.MAX_VALUE, 0xffffffffL, -1L};
            Object[] one = {1, 1L, 1L, 1L};
            for (int i=0; i<classes.length; i++) {
                var type = dev.yog.script.Type.Of(classes[i]);
                var args = new dev.yog.script.Type[]{type,type};
                var add = math.GetMethod("SaturatingAdd",args);
                var mul = math.GetMethod("SaturatingMultiply",args);
                var sub = math.GetMethod("SaturatingSubtract",args);
                if (add==null || mul==null || sub==null) return "missing "+classes[i];
                if (!max[i].equals(add.Invoke(null,new Object[]{max[i],one[i]}))
                    || !max[i].equals(mul.Invoke(null,new Object[]{max[i],max[i]}))
                    || !one[i].equals(sub.Invoke(null,new Object[]{one[i],i==0?(Object)0:(Object)0L})))
                    return "incorrect "+classes[i];
            }
            return "PASS";
        }).get()
        "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
