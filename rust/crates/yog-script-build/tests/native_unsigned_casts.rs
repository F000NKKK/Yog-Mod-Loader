//! Unsigned integral casts retain exactly the same bits on both backends.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/UnsignedWireCasts.ys");

#[test]
fn explicit_unsigned_to_signed_casts_preserve_bits_in_native_code() {
    let code = lower("UnsignedWireCasts.ys", SOURCE)
        .unwrap_or_else(|error| panic!("{error:#?}"))
        .code;
    let root = std::env::temp_dir().join(format!("yog-unsigned-casts-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn compare(wide: u64) {{
    let narrow = wide as u32;
    assert_eq!(YsUnsignedWireCasts::ys_Pack(narrow), narrow as i32);
    assert_eq!(YsUnsignedWireCasts::ys_Widen(narrow), i64::from(narrow));
    assert_eq!(YsUnsignedWireCasts::ys_LowWord(wide), wide as i32);
    assert_eq!(YsUnsignedWireCasts::ys_WholeWord(wide), wide as i64);
}}
fn main() {{
    for value in [0,1,0x7fff_ffff,0x8000_0000,0xffff_ffff,0x1_0000_0000,
        i64::MAX as u64,1u64<<63,u64::MAX-1,u64::MAX] {{ compare(value); }}
    let mut random=0x594f_4753_4361_7374u64;
    for _ in 0..65536 {{
        random=random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        compare(random);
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
fn explicit_unsigned_to_signed_casts_match_real_jvm() {
    let Some(result) = support::run(
        &[("UnsignedWireCasts.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
    class Probe {
        boolean compare(long wide) {
            long narrow=wide & 0xffffffffL;
            return t.UnsignedWireCastsScript.UnsignedWireCasts.Pack(narrow)==(int)narrow
                && t.UnsignedWireCastsScript.UnsignedWireCasts.Widen(narrow)==narrow
                && t.UnsignedWireCastsScript.UnsignedWireCasts.LowWord(wide)==(int)wide
                && t.UnsignedWireCastsScript.UnsignedWireCasts.WholeWord(wide)==wide;
        }
    }
    var probe=new Probe();
    for(long value:new long[]{0,1,0x7fffffffL,0x80000000L,0xffffffffL,0x100000000L,
        Long.MAX_VALUE,Long.MIN_VALUE,-2,-1}) if(!probe.compare(value)) return "boundary";
    long random=0x594f475343617374L;
    for(int i=0;i<65536;i++) {
        random=random*6364136223846793005L+1442695040888963407L;
        if(!probe.compare(random)) return "random";
    }
    return "PASS";
}).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn checked_or_signed_to_unsigned_casts_are_not_silently_admitted() {
    for source in [
        "public sealed class Bad { public static i32 Cast(u32 x) => checked((i32)x); }",
        "public sealed class Bad { public static u32 Cast(i32 x) => (u32)x; }",
        "public sealed class Bad { public static u8 Cast(u64 x) => (u8)x; }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}
