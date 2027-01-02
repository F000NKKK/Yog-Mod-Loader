//! Unsigned integers and binary floating-point conversions agree on
//! both targets, including non-finite inputs and exact storage bounds.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class UnsignedFloatCasts {
    public static f32 ByteFloat(u8 value) => (f32)value;
    public static f32 WordFloat(u16 value) => (f32)value;
    public static f32 DwordFloat(u32 value) => (f32)value;
    public static f32 QwordFloat(u64 value) => (f32)value;
    public static f64 ByteDouble(u8 value) => (f64)value;
    public static f64 WordDouble(u16 value) => (f64)value;
    public static f64 DwordDouble(u32 value) => (f64)value;
    public static f64 QwordDouble(u64 value) => (f64)value;
    public static u8 FloatByte(f32 value) => (u8)value;
    public static u16 FloatWord(f32 value) => (u16)value;
    public static u32 FloatDword(f32 value) => (u32)value;
    public static u64 FloatQword(f32 value) => (u64)value;
    public static u8 DoubleByte(f64 value) => (u8)value;
    public static u16 DoubleWord(f64 value) => (u16)value;
    public static u32 DoubleDword(f64 value) => (u32)value;
    public static u64 DoubleQword(f64 value) => (u64)value;
}
"#;

#[test]
fn rust_uses_exact_primitive_conversions() {
    let code = lower("UnsignedFloatCasts.ys", SOURCE).unwrap().code;
    let root = std::env::temp_dir().join(format!("yog-unsigned-floats-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(
        &input,
        format!(
            "{code}\n{}",
            r#"
use YsUnsignedFloatCasts as Cast;
fn check(word: u64, single: f32, double: f64) {
    let n = word as u32;
    assert_eq!(Cast::ys_QwordFloat(word).to_bits(), (word as f32).to_bits());
    assert_eq!(Cast::ys_QwordDouble(word).to_bits(), (word as f64).to_bits());
    assert_eq!(Cast::ys_FloatQword(single), single as u64);
    assert_eq!(Cast::ys_DoubleQword(double), double as u64);
    assert_eq!(Cast::ys_ByteFloat(n as u8), n as u8 as f32);
    assert_eq!(Cast::ys_WordFloat(n as u16), n as u16 as f32);
    assert_eq!(Cast::ys_DwordFloat(n), n as f32);
    assert_eq!(Cast::ys_ByteDouble(n as u8), n as u8 as f64);
    assert_eq!(Cast::ys_WordDouble(n as u16), n as u16 as f64);
    assert_eq!(Cast::ys_DwordDouble(n), n as f64);
    assert_eq!(Cast::ys_FloatByte(single), single as u8);
    assert_eq!(Cast::ys_FloatWord(single), single as u16);
    assert_eq!(Cast::ys_FloatDword(single), single as u32);
    assert_eq!(Cast::ys_DoubleByte(double), double as u8);
    assert_eq!(Cast::ys_DoubleWord(double), double as u16);
    assert_eq!(Cast::ys_DoubleDword(double), double as u32);
}
fn main() {
    for value in [f64::NAN, f64::NEG_INFINITY, -1.0, -0.0, 0.0, 0.99, 254.99,
        255.0, 255.99, 256.0, 65535.0, 65536.0, 16777217.0, 4294967294.99,
        4294967295.0, 4294967296.0, 2f64.powi(63)-1024.0, 2f64.powi(63), 2f64.powi(63)+2048.0, 2f64.powi(64)-2048.0, 2f64.powi(64), f64::INFINITY] {
        check(value as u64, value as f32, value);
    }
    // Rounding boundaries around the full-width unsigned top bit.
    for shift in [10, 11, 38, 39, 40] {
        let half = (1u64 << 63) + (1u64 << shift);
        for n in [half - 1, half, half + 1, u64::MAX] {
            check(n, n as f32, n as f64);
        }
    }
    let mut bits = 1u64;
    for _ in 0..65536 {
        bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1);
        check(bits, f32::from_bits((bits >> 32) as u32), f64::from_bits(bits));
    }
}
"#
        ),
    )
    .unwrap();
    for level in ["0", "3"] {
        let exe = root.join(format!("probe-{level}{}", std::env::consts::EXE_SUFFIX));
        let result = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "-C",
                &format!("opt-level={level}"),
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
fn jvm_saturates_float_conversions_and_preserves_unsigned_magnitude() {
    let Some(result) = support::run(
        &[("UnsignedFloatCasts.ys", SOURCE)],
        r#"
((java.util.function.Supplier<String>) () -> {
    class Probe {
        long expected(double value, long max) {
            if (Double.isNaN(value) || value <= 0.0) return 0L;
            if (value >= max) return max;
            return (long)value;
        }
        long expected64(double value) {
            if (!(value > 0.0)) return 0L;
            if (value >= 0x1.0p64) return -1L;
            return new java.math.BigDecimal(value).toBigInteger().longValue();
        }
        boolean check(long word, float f, double d) {
            long n = word & 0xffffffffL;
            var exact = new java.math.BigInteger(Long.toUnsignedString(word));
            int b = (int)(n & 255L), w = (int)(n & 65535L);
            return Float.floatToRawIntBits(t.UnsignedFloatCastsScript.UnsignedFloatCasts.QwordFloat(word)) == Float.floatToRawIntBits(exact.floatValue())
                && Double.doubleToRawLongBits(t.UnsignedFloatCastsScript.UnsignedFloatCasts.QwordDouble(word)) == Double.doubleToRawLongBits(exact.doubleValue())
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.FloatQword(f) == expected64(f)
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.DoubleQword(d) == expected64(d)
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.ByteFloat(b) == (float)b
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.WordFloat(w) == (float)w
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.DwordFloat(n) == (float)n
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.ByteDouble(b) == (double)b
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.WordDouble(w) == (double)w
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.DwordDouble(n) == (double)n
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.FloatByte(f) == expected(f, 255)
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.FloatWord(f) == expected(f, 65535)
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.FloatDword(f) == expected(f, 4294967295L)
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.DoubleByte(d) == expected(d, 255)
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.DoubleWord(d) == expected(d, 65535)
                && t.UnsignedFloatCastsScript.UnsignedFloatCasts.DoubleDword(d) == expected(d, 4294967295L);
        }
    }
    var probe = new Probe();
    for (double d : new double[]{Double.NaN, Double.NEGATIVE_INFINITY, -1.0, -0.0, 0.0, 0.99,
        254.99, 255, 255.99, 256, 65535, 65536, 16777217, 4294967294.99, 4294967295., 4294967296., Math.nextDown(0x1.0p63), 0x1.0p63, Math.nextUp(0x1.0p63), Math.nextDown(0x1.0p64), 0x1.0p64, Double.POSITIVE_INFINITY})
        if (!probe.check(probe.expected64(d), (float)d, d)) return "boundary " + d;
    for (int shift : new int[]{10, 11, 38, 39, 40}) {
        long half = Long.MIN_VALUE + (1L << shift);
        for (long n : new long[]{half-1, half, half+1, -1L})
            if (!probe.check(n, 0, 0)) return "rounding " + Long.toUnsignedString(n);
    }
    long bits = 1;
    for (int i = 0; i < 65536; i++) {
        bits = bits * 6364136223846793005L + 1;
        if (!probe.check(bits, Float.intBitsToFloat((int)(bits >>> 32)), Double.longBitsToDouble(bits))) return "random";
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
fn jvm_checked_unsigned_cast_preserves_binary_value_and_rejects_overflow() {
    // Decimal.valueOf rounds the exact binary integer near 2^64. Checking
    // an unsigned conversion must not round it through a decimal string.
    let Some(result) = support::run(
        &[(
            "CheckedUnsigned.ys",
            r#"
        public sealed class CheckedUnsigned {
            public static u64 FromSingle(f32 value) => checked((u64)value);
            public static u64 FromDouble(f64 value) => checked((u64)value);
        }
        "#,
        )],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for (double d : new double[]{0, -0.0, 0.9, Math.nextDown(0x1.0p63),
                    0x1.0p63, Math.nextUp(0x1.0p63), Math.nextDown(0x1.0p64)}) {
                long exact = new java.math.BigDecimal(d).toBigInteger().longValue();
                if (t.CheckedUnsignedScript.CheckedUnsigned.FromDouble(d) != exact) return "checked double";
            }
            for (float f : new float[]{0, -0.0f, 0.9f, Math.nextDown(0x1.0p63f),
                    0x1.0p63f, Math.nextUp(0x1.0p63f), Math.nextDown(0x1.0p64f)}) {
                long exact = new java.math.BigDecimal((double)f).toBigInteger().longValue();
                if (t.CheckedUnsignedScript.CheckedUnsigned.FromSingle(f) != exact) return "checked single";
            }
            for (double bad : new double[]{Double.NaN, Double.NEGATIVE_INFINITY, -1.0, 0x1.0p64, Double.POSITIVE_INFINITY}) {
                try { t.CheckedUnsignedScript.CheckedUnsigned.FromDouble(bad); return "accepted overflow"; }
                catch (dev.yog.script.YsPanic expected) {}
            }
            return "PASS";
        }).get()
        "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
