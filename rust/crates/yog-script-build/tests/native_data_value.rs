//! Both code generators use the same canonical game data, not an SNBT wrapper.
mod support;
use yog_script_build::native::lower;

// The fixture is freshly regenerated below and compiled against the real SDK.
#[allow(
    clippy::new_without_default,
    clippy::needless_return,
    clippy::double_parens,
    clippy::manual_unwrap_or,
    clippy::manual_unwrap_or_default,
    dead_code
)]
mod generated {
    include!("fixtures/native_data_value.g.rs");
}

const SOURCE: &str = r#"
using DataValue = Yog.Data.DataValue;
public sealed class DataProbe {
    public static i8 ReadByte(i8 value) {
        let data = DataValue.Of(value);
        return data.TryByte() ?? (i8)0;
    }
    public static bool KindByte(i8 value) {
        let data = DataValue.Of(value);
        let vByte = data.TryByte();
        let vShort = data.TryShort();
        let vInt = data.TryInt();
        let vLong = data.TryLong();
        let vFloat = data.TryFloat();
        let vDouble = data.TryDouble();
        return vByte != null && vShort == null && vInt == null && vLong == null && vFloat == null && vDouble == null;
    }
    public static i16 ReadShort(i16 value) {
        let data = DataValue.Of(value);
        return data.TryShort() ?? (i16)0;
    }
    public static bool KindShort(i16 value) {
        let data = DataValue.Of(value);
        let vByte = data.TryByte();
        let vShort = data.TryShort();
        let vInt = data.TryInt();
        let vLong = data.TryLong();
        let vFloat = data.TryFloat();
        let vDouble = data.TryDouble();
        return vByte == null && vShort != null && vInt == null && vLong == null && vFloat == null && vDouble == null;
    }
    public static i32 ReadInt(i32 value) {
        let data = DataValue.Of(value);
        return data.TryInt() ?? 0;
    }
    public static bool KindInt(i32 value) {
        let data = DataValue.Of(value);
        let vByte = data.TryByte();
        let vShort = data.TryShort();
        let vInt = data.TryInt();
        let vLong = data.TryLong();
        let vFloat = data.TryFloat();
        let vDouble = data.TryDouble();
        return vByte == null && vShort == null && vInt != null && vLong == null && vFloat == null && vDouble == null;
    }
    public static i64 ReadLong(i64 value) {
        let data = DataValue.Of(value);
        return data.TryLong() ?? (i64)0;
    }
    public static bool KindLong(i64 value) {
        let data = DataValue.Of(value);
        let vByte = data.TryByte();
        let vShort = data.TryShort();
        let vInt = data.TryInt();
        let vLong = data.TryLong();
        let vFloat = data.TryFloat();
        let vDouble = data.TryDouble();
        return vByte == null && vShort == null && vInt == null && vLong != null && vFloat == null && vDouble == null;
    }
    public static f32 ReadFloat(f32 value) {
        let data = DataValue.Of(value);
        return data.TryFloat() ?? (f32)0;
    }
    public static bool KindFloat(f32 value) {
        let data = DataValue.Of(value);
        let vByte = data.TryByte();
        let vShort = data.TryShort();
        let vInt = data.TryInt();
        let vLong = data.TryLong();
        let vFloat = data.TryFloat();
        let vDouble = data.TryDouble();
        return vByte == null && vShort == null && vInt == null && vLong == null && vFloat != null && vDouble == null;
    }
    public static f64 ReadDouble(f64 value) {
        let data = DataValue.Of(value);
        return data.TryDouble() ?? (f64)0;
    }
    public static bool KindDouble(f64 value) {
        let data = DataValue.Of(value);
        let vByte = data.TryByte();
        let vShort = data.TryShort();
        let vInt = data.TryInt();
        let vLong = data.TryLong();
        let vFloat = data.TryFloat();
        let vDouble = data.TryDouble();
        return vByte == null && vShort == null && vInt == null && vLong == null && vFloat == null && vDouble != null;
    }
}
"#;

#[test]
fn native_exact_scalar() {
    let generated = lower("DataProbe.ys", SOURCE).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.requires_sdk());
    assert!(generated.code.contains("::yog_api::DataValue::Int"));
    assert!(generated.code.contains(".try_int()"));
    assert!(generated.code.contains(".try_long()"));
    if std::env::var_os("YOG_UPDATE_DATA_FIXTURE").is_some() {
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/native_data_value.g.rs"
            ),
            format!("{}\n", generated.code.trim_end()),
        )
        .unwrap();
    } else {
        assert_eq!(
            generated.code.trim_end(),
            include_str!("fixtures/native_data_value.g.rs").trim_end()
        );
    }
    assert!(!generated.code.contains(".clone()"));
    use generated::YsDataProbe as Probe;
    for i in 0..256i32 {
        let b = i as i8;
        let s = (i * 257) as i16;
        let n = i32::MIN + 65537 * i;
        let l = i64::MIN + 4294967297 * i64::from(i);
        let f = f32::from_bits(match i {
            0 => 0x80000000,
            1 => 0x7fc00042,
            _ => i as u32,
        });
        let d = f64::from_bits(match i {
            0 => 0x8000000000000000,
            1 => 0x7ff8000000000042,
            _ => i as u64,
        });
        assert_eq!(Probe::ys_ReadByte(b), b);
        assert_eq!(Probe::ys_ReadShort(s), s);
        assert_eq!(Probe::ys_ReadInt(n), n);
        assert_eq!(Probe::ys_ReadLong(l), l);
        assert_eq!(Probe::ys_ReadFloat(f).to_bits(), f.to_bits());
        assert_eq!(Probe::ys_ReadDouble(d).to_bits(), d.to_bits());
        assert!(Probe::ys_KindByte(b));
        assert!(Probe::ys_KindShort(s));
        assert!(Probe::ys_KindInt(n));
        assert!(Probe::ys_KindLong(l));
        assert!(Probe::ys_KindFloat(f));
        assert!(Probe::ys_KindDouble(d));
    }
}

#[test]
fn authored_data_value_remains_an_authored_type() {
    let source = r#"public sealed class DataValue {
        public static i32 Of(i32 value) => value + 1;
        public static i32 Read() => DataValue.Of(41);
    }"#;
    let generated = lower("Shadow.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!generated.requires_sdk());
    assert!(!generated.code.contains("::yog_api::DataValue"));
    if let Some(result) = support::run(&[("Shadow.ys", source)], "t.ShadowScript.DataValue.Read()")
    {
        assert_eq!(result, "42");
    }
}

#[test]
fn jvm_exact_scalar() {
    let result = support::run(
        &[("DataProbe.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
            for (int i = 0; i < 256; i++) {
                byte b = (byte)i;
                short s = (short)(i * 257);
                int n = Integer.MIN_VALUE + 65537 * i;
                long l = Long.MIN_VALUE + 4294967297L * i;
                float f = Float.intBitsToFloat(i == 0 ? 0x80000000 : i == 1 ? 0x7fc00042 : i);
                double d = Double.longBitsToDouble(i == 0 ? 0x8000000000000000L : i == 1 ? 0x7ff8000000000042L : i);
                if (t.DataProbeScript.DataProbe.ReadByte(b) != b
                    || t.DataProbeScript.DataProbe.ReadShort(s) != s
                    || t.DataProbeScript.DataProbe.ReadInt(n) != n
                    || t.DataProbeScript.DataProbe.ReadLong(l) != l
                    || Float.floatToRawIntBits(t.DataProbeScript.DataProbe.ReadFloat(f)) != Float.floatToRawIntBits(f)
                    || Double.doubleToRawLongBits(t.DataProbeScript.DataProbe.ReadDouble(d)) != Double.doubleToRawLongBits(d)
                    || !t.DataProbeScript.DataProbe.KindByte(b)
                    || !t.DataProbeScript.DataProbe.KindShort(s)
                    || !t.DataProbeScript.DataProbe.KindInt(n)
                    || !t.DataProbeScript.DataProbe.KindLong(l)
                    || !t.DataProbeScript.DataProbe.KindFloat(f)
                    || !t.DataProbeScript.DataProbe.KindDouble(d)) return "FAIL " + i;
            }
            return "PASS";
        }).get()"#,
    );
    if let Some(result) = result {
        assert_eq!(result, "PASS");
    }
}
