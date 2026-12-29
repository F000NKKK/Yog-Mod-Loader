//! Exact unsigned min/max/clamp on both generated native and JVM paths.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class UnsignedExtrema {
    public static u8 Min8(u8 a, u8 b) => Math.Min(a,b);
    public static u8 Max8(u8 a, u8 b) => Math.Max(a,b);
    public static u8 Clamp8(u8 value, u8 low, u8 high) => Math.Clamp(value,low,high);
    public static u32 Min32(u32 a, u32 b) => Math.Min(a,b);
    public static u32 Max32(u32 a, u32 b) => Math.Max(a,b);
    public static u32 Clamp32(u32 value, u32 low, u32 high) => Math.Clamp(value,low,high);
    public static u64 Min64(u64 a, u64 b) => Math.Min(a,b);
    public static u64 Max64(u64 a, u64 b) => Math.Max(a,b);
    public static u64 Clamp64(u64 value, u64 low, u64 high) => Math.Clamp(value,low,high);
}
"#;

#[test]
fn native_extrema_match_rust_in_debug_and_release() {
    let code = lower("UnsignedExtrema.ys", SOURCE).unwrap().code;
    assert!(code.contains("std::cmp::min"));
    assert!(code.contains("std::cmp::max"));
    assert!(code.contains(".clamp("));
    let root = std::env::temp_dir().join(format!("yog-unsigned-extrema-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut random=0x594f475343617374u64;
    for _ in 0..65536 {{
        random=random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let a=random; let b=random.rotate_left(27); let c=random.rotate_right(19);
        let (x,y,z)=(a as u8,b as u8,c as u8);
        assert_eq!(YsUnsignedExtrema::ys_Min8(x,y),x.min(y));
        assert_eq!(YsUnsignedExtrema::ys_Max8(x,y),x.max(y));
        assert_eq!(YsUnsignedExtrema::ys_Clamp8(z,x.min(y),x.max(y)),z.clamp(x.min(y),x.max(y)));
        let (x,y,z)=(a as u32,b as u32,c as u32);
        assert_eq!(YsUnsignedExtrema::ys_Min32(x,y),x.min(y));
        assert_eq!(YsUnsignedExtrema::ys_Max32(x,y),x.max(y));
        assert_eq!(YsUnsignedExtrema::ys_Clamp32(z,x.min(y),x.max(y)),z.clamp(x.min(y),x.max(y)));
        assert_eq!(YsUnsignedExtrema::ys_Min64(a,b),a.min(b));
        assert_eq!(YsUnsignedExtrema::ys_Max64(a,b),a.max(b));
        assert_eq!(YsUnsignedExtrema::ys_Clamp64(c,a.min(b),a.max(b)),c.clamp(a.min(b),a.max(b)));
    }}
    for a in 0..=u8::MAX {{for b in 0..=u8::MAX {{
        assert_eq!(YsUnsignedExtrema::ys_Min8(a,b),a.min(b));
        assert_eq!(YsUnsignedExtrema::ys_Max8(a,b),a.max(b));
    }}}}
    assert_eq!(YsUnsignedExtrema::ys_Max64(0, u64::MAX),u64::MAX);
    assert_eq!(YsUnsignedExtrema::ys_Min32(u32::MAX,0),0);
    assert!(std::panic::catch_unwind(||YsUnsignedExtrema::ys_Clamp8(1,2,1)).is_err());
    assert!(std::panic::catch_unwind(||YsUnsignedExtrema::ys_Clamp32(1,u32::MAX,1)).is_err());
    assert!(std::panic::catch_unwind(||YsUnsignedExtrema::ys_Clamp64(1,u64::MAX,1)).is_err());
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
        assert!(Command::new(exe).output().unwrap().status.success());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn jvm_extrema_match_unsigned_magnitude_and_reject_reversed_bounds() {
    let Some(result) = support::run(
        &[("UnsignedExtrema.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            class Probe {
                java.math.BigInteger n(long a) { return new java.math.BigInteger(Long.toUnsignedString(a)); }
                boolean test(long a,long b,long c) {
                    var A=n(a); var B=n(b); var C=n(c);
                    long lo=A.min(B).longValue(); long hi=A.max(B).longValue();
                    if (t.UnsignedExtremaScript.UnsignedExtrema.Min64(a,b)!=lo || t.UnsignedExtremaScript.UnsignedExtrema.Max64(a,b)!=hi || t.UnsignedExtremaScript.UnsignedExtrema.Clamp64(c,lo,hi)!=C.max(A.min(B)).min(A.max(B)).longValue()) return false;
                    long x=a&0xffffffffL,y=b&0xffffffffL,z=c&0xffffffffL;
                    lo=java.lang.Math.min(x,y); hi=java.lang.Math.max(x,y);
                    if (t.UnsignedExtremaScript.UnsignedExtrema.Min32(x,y)!=lo || t.UnsignedExtremaScript.UnsignedExtrema.Max32(x,y)!=hi || t.UnsignedExtremaScript.UnsignedExtrema.Clamp32(z,lo,hi)!=java.lang.Math.min(java.lang.Math.max(z,lo),hi)) return false;
                    int p=(int)a&255,q=(int)b&255,r=(int)c&255;
                    int l=java.lang.Math.min(p,q),h=java.lang.Math.max(p,q);
                    return t.UnsignedExtremaScript.UnsignedExtrema.Min8(p,q)==l && t.UnsignedExtremaScript.UnsignedExtrema.Max8(p,q)==h && t.UnsignedExtremaScript.UnsignedExtrema.Clamp8(r,l,h)==java.lang.Math.min(java.lang.Math.max(r,l),h);
                }
            }
            var p=new Probe();
            long random=0x594f475343617374L;
            for(int i=0;i<65536;i++) {
                random=random*6364136223846793005L+1442695040888963407L;
                if(!p.test(random,Long.rotateLeft(random,27),Long.rotateRight(random,19)))return "mismatch "+i;
            }
            for(int first=0;first<256;first++)for(int second=0;second<256;second++)if(!p.test(first,second,127))return "byte error";
            if(!p.test(0,-1L,Long.MIN_VALUE))return "sign boundary";
            try{t.UnsignedExtremaScript.UnsignedExtrema.Clamp8(0,255,1);return "invalid byte range";}catch(IllegalArgumentException expected){}
            try{t.UnsignedExtremaScript.UnsignedExtrema.Clamp32(0,0xffffffffL,1);return "invalid u32 range";}catch(IllegalArgumentException expected){}
            try{t.UnsignedExtremaScript.UnsignedExtrema.Clamp64(0,-1L,1);return "invalid u64 range";}catch(IllegalArgumentException expected){}
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn reflected_extrema_keep_unsigned_and_signed_overloads_distinct() {
    let Some(result) = support::run(
        &[],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var math=dev.yog.script.Type.Of(dev.yog.script.Math.class);
            Class<?>[] classes={dev.yog.script.host.Byte.class,dev.yog.script.host.UInt32.class,dev.yog.script.host.UInt64.class};
            // Reflection has the same normalized carriers as codegen.
            Object[] high={(Object)255,(Object)0xffffffffL,(Object)(-1L)};
            Object[] low={(Object)1,(Object)1L,(Object)1L};
            Object[] zero={(Object)0,(Object)0L,(Object)0L};
            for(int i=0;i<classes.length;i++) {
                var t=dev.yog.script.Type.Of(classes[i]);
                var min=math.GetMethod("Min",new dev.yog.script.Type[]{t,t});
                var max=math.GetMethod("Max",new dev.yog.script.Type[]{t,t});
                var clamp=math.GetMethod("Clamp",new dev.yog.script.Type[]{t,t,t});
                if(min==null || max==null || clamp==null)return "missing "+classes[i];
                if(!low[i].equals(min.Invoke(null,new Object[]{high[i],low[i]})))return "min "+classes[i];
                if(!high[i].equals(max.Invoke(null,new Object[]{high[i],low[i]})))return "max "+classes[i];
                if(!low[i].equals(clamp.Invoke(null,new Object[]{zero[i],low[i],high[i]})))return "clamp "+classes[i];
            }
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
