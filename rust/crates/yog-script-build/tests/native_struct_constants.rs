//! Literal constants share one scalar representation in generated native types.
#[allow(dead_code)]
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const AXES: &str = r#"
public readonly struct Axes(f32 x, f32 y) {
    public const f32 Minimum = 0.4f32;
    public const f32 Maximum = 3.0f32;
    private const f32 Scale = 2.0f32;
    public const bool Enabled = true;
    public const string Id = "yog:test/😀";
    public const i8 Small = -128i8;
    public const i8 SmallNegative = -17i8;
    public const u8 Byte = 255u8;
    public const i16 Short = -32768i16;
    public const i16 ShortNegative = -19i16;
    public const u16 Word = 65535u16;
    public const i32 Int = -2147483648i32;
    public const u32 Dword = 4294967295u32;
    public const i64 Long = -9223372036854775808i64;
    public const u64 Qword = 18446744073709551615u64;
    public const f64 Double = 0.125;
    public const f32 NegativeZero = -0.0f32;
    public f32 X = x;
    public f32 Y = y;
    public Axes Offset(f32 dx) => new Axes(X + dx * Scale, Y);
    public f32 Clamped() => X < Minimum ? Minimum : X > Axes.Maximum ? Axes.Maximum : X;
}
"#;
const MODULE: &str = r#"
mod Values {
    const u16 Word = 65535u16;
    const bool Flag = true;
    const string Id = "yog:test/😀";
    const i64 Long = -9223372036854775808i64;
    public static bool Check() => Flag && Word == Axes.Word && Long == Axes.Long && Id == Axes.Id;
}
"#;
const CONSUMER: &str = r#"
public sealed class Consumer {
    private const u64 Wide = 18446744073709551615u64;
    private const bool IsEnabled = true;
    private const f64 Fraction = 0.125;
    public const string Id = "yog:test/😀";
    private const string Empty = "";
    public static bool Check() => Empty.Length == 0 && Id == Axes.Id && IsEnabled && Wide == Axes.Qword && Fraction == Axes.Double && Axes.Enabled && Axes.Small == -128i8 && Axes.SmallNegative == -17i8 && Axes.Byte == 255u8 &&
        Axes.Short == -32768i16 && Axes.ShortNegative == -19i16 && Axes.Word == 65535u16 && Axes.Int == -2147483648i32 &&
        Axes.Dword == 4294967295u32 && Axes.Long == -9223372036854775808i64 &&
        Axes.Qword == 18446744073709551615u64 && Axes.Double == 0.125;
}
"#;

#[test]
fn scalar_and_string_constants_are_not_instance_storage() {
    let code = lower_project(&[
        NativeSource {
            name: "Axes.ys",
            text: AXES,
        },
        NativeSource {
            name: "Consumer.ys",
            text: CONSUMER,
        },
        NativeSource {
            name: "Values.ys",
            text: MODULE,
        },
    ])
    .unwrap()
    .code;
    let work = std::env::temp_dir().join(format!("yog-struct-constants-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    fs::write(
        &source,
        format!(
            r#"
mod generated {{ {code} }}
fn main() {{
    assert_eq!(std::mem::size_of::<generated::YsAxes>(),8);
    let _consumer=generated::YsConsumer::new();
    assert!(generated::YsConsumer::ys_Check());
    assert!(generated::ys_Check());
    assert_eq!(generated::YsAxes::k_Maximum,3.0);
    const ID: &str = generated::YsConsumer::k_Id;
    assert_eq!(ID, generated::YsAxes::k_Id);
    assert_eq!(ID, "yog:test/😀");
    assert_eq!(generated::YsAxes::k_NegativeZero.to_bits(),0x80000000);
    for seed in 0..65536u32 {{
        let x=(seed as f32-32768.0)/8192.0;
        let p=generated::YsAxes::new(x,0.0);
        let q=p.ys_Offset(0.5);
        assert_eq!(q.ys_X(), x+1.0);
        assert_eq!(q.ys_Y(), 0.0);
        assert_eq!(q.ys_Clamped(), (x+1.0).clamp(0.4,3.0));
    }}
}}
"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let out = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn the_same_constants_and_clamped_values_on_real_jvm() {
    let Some(result) = support::run(
        &[
            ("Axes.ys", AXES),
            ("Consumer.ys", CONSUMER),
            ("Values.ys", MODULE),
        ],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            if(Float.floatToRawIntBits(t.AxesScript.Axes.NegativeZero)!=0x80000000) return "negative zero";
            if(!t.ConsumerScript.Consumer.Check() || !t.ValuesScript.Values.Check()) return "constants";
            for(int i=0;i<65536;i++) {
                float x=(i-32768.0f)/8192.0f;
                var q=new t.AxesScript.Axes(x,0).Offset(0.5f);
                if(q.X!=x+1.0f || q.Clamped()!=Math.max(0.4f,Math.min(3.0f,x+1.0f))) return "clamp";
            }
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
