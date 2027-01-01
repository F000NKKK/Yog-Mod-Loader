//! Exact-width unsigned scalar expressions preserve the same bit patterns.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCE: &str = r#"
mod Bits {
    public static u32 Left(u32 value, i32 count) => value << count;
    public static u32 Right(u32 value, i32 count) => value >> count;
    public static u32 Mixed(u32 a, u32 b) => ((a + b) ^ (a - b)) | (a * b);
    public static u32 Flip(u32 a) => ~a;
    public static u32 Ratio(u32 a, u32 b) => (a / b) ^ (a % b);
    public static u32 Shade(u32 c) {
        let r = (((c >> 16) & 255u32) * 3u32 / 4u32) << 16;
        let g = (((c >> 8) & 255u32) * 3u32 / 4u32) << 8;
        let b = (c & 255u32) * 3u32 / 4u32;
        return (c & 4278190080u32) | r | g | b;
    }
    public static u64 Wide(u64 a, u64 b, i32 count) =>
        (a << count) ^ (b >> count) ^ (~a & b);
}
"#;

#[test]
fn unsigned_expressions_match_rust_and_jvm() {
    let code = lower_project(&[NativeSource {
        name: "Bits.ys",
        text: SOURCE,
    }])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    let root = std::env::temp_dir().join(format!("yog-unsigned-exprs-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("main.rs");
    let exe = root.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, format!(r#"{code}
fn main() {{
    let values = [0u32,1,127,255,65535,0x80000000,0xffffffff,0x12345678];
    for a in values {{
        for count in [-129i32,-65,-64,-33,-32,-1,0,1,31,32,33,63,64,65,129,i32::MAX,i32::MIN] {{
            assert_eq!(ys_Left(a,count),a.wrapping_shl(count as u32));
            assert_eq!(ys_Right(a,count),a.wrapping_shr(count as u32));
            let x=(u64::from(a)<<32)|u64::from(!a);
            let y=!(x.rotate_left(13));
            assert_eq!(ys_Wide(x,y,count),x.wrapping_shl(count as u32)^y.wrapping_shr(count as u32)^(!x&y));
        }}
        assert_eq!(ys_Flip(a),!a);
        let [alpha,r,g,b]=a.to_be_bytes();
        let shade=|x:u8| (u32::from(x)*3/4) as u8;
        assert_eq!(ys_Shade(a),u32::from_be_bytes([alpha,shade(r),shade(g),shade(b)]));
        for b in values {{
            assert_eq!(ys_Mixed(a,b),(a.wrapping_add(b)^a.wrapping_sub(b))|a.wrapping_mul(b));
            if b!=0 {{ assert_eq!(ys_Ratio(a,b),(a/b)^(a%b)); }}
        }}
    }}
}}
"#)).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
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
    fs::remove_dir_all(root).unwrap();
    if let Some(result) = support::run(
        &[("Bits.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            long[] values={0L,1L,127L,255L,65535L,0x80000000L,0xffffffffL,0x12345678L};
            int[] counts={-129,-65,-64,-33,-32,-1,0,1,31,32,33,63,64,65,129,Integer.MAX_VALUE,Integer.MIN_VALUE};
            for(long value:values) {
                for(int n:counts) {
                    if(t.BitsScript.Bits.Left(value,n)!=Integer.toUnsignedLong((int)value<<n)
                       || t.BitsScript.Bits.Right(value,n)!=Integer.toUnsignedLong((int)value>>>n)) return "shift";
                    long x=(value<<32)|((~value)&0xffffffffL), y=~Long.rotateLeft(x,13);
                    if(t.BitsScript.Bits.Wide(x,y,n)!=((x<<n)^(y>>>n)^(~x&y))) return "wide";
                }
                if(t.BitsScript.Bits.Flip(value)!=((~value)&0xffffffffL)) return "flip";
                long shade=(value&0xff000000L)|((((value>>>16)&255)*3/4)<<16)|((((value>>>8)&255)*3/4)<<8)|((value&255)*3/4);
                if(t.BitsScript.Bits.Shade(value)!=shade) return "shade";
                for(long b:values) {
                    long expected=(((value+b)^(value-b))|(value*b))&0xffffffffL;
                    if(t.BitsScript.Bits.Mixed(value,b)!=expected) return "mixed";
                    if(b!=0 && t.BitsScript.Bits.Ratio(value,b)!=((value/b)^(value%b))) return "ratio";
                }
            }
            return "PASS";
        }).get()
    "#,
    ) {
        assert_eq!(result, "PASS");
    }
}
