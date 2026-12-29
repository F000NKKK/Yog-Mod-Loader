//! Static record factories share the native value ABI without helper classes.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const RECORD: &str = r#"
public record Pixel(f32 Red, f32 Green, f32 Blue) {
    private static f32 Expand(u8 value) => (f32)(i32)value;
    public static Pixel Decode(u8 packed) => new Pixel(Expand(packed), 1.0f32, 2.0f32);
    public static u64 Identity(u64 value) => value;
    public static Pixel Copy(Pixel value) => value;
    public static Pixel FromComponent(f32 red) => new Pixel(red, 0.0f32, 0.0f32);
    public static f64 Exact(f64 value) => value;
    public readonly f32 Shade(f32 light) => Red * light;
}
"#;
const CONSUMER: &str = r#"
public sealed class Consumer {
    public static Pixel Read(u8 packed) => Pixel.Copy(Pixel.Decode(packed));
    public static u64 Word(u64 value) => Pixel.Identity(value);
    public static f64 Scalar(f64 value) => Pixel.Exact(value);
}
"#;

#[test]
fn record_factory_is_a_native_value_without_instance_or_allocation() {
    let code = lower_project(&[
        NativeSource {
            name: "Pixel.ys",
            text: RECORD,
        },
        NativeSource {
            name: "Consumer.ys",
            text: CONSUMER,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("pub fn ys_Decode(v_packed: u8)"));
    assert!(code.contains("YsPixel::ys_Decode"));
    assert!(code.contains("Self::ys_Expand"));
    assert!(!code.contains("Box<") && !code.contains("Vec<"));
    let root = std::env::temp_dir().join(format!("yog-record-factory-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(std::mem::size_of::<YsPixel>(),12);
    assert_eq!(YsPixel::ys_FromComponent(23.0).ys_Red(),23.0);
    for value in 0..=u8::MAX {{
        let pixel=YsConsumer::ys_Read(value);
        assert_eq!(pixel.ys_Red(),f32::from(value));
        assert_eq!(pixel.ys_Green(),1.0);
        assert_eq!(pixel.ys_Blue(),2.0);
        assert_eq!(pixel.ys_Shade(0.5),f32::from(value)*0.5);
    }}
    for value in [0,u64::MAX,1<<63] {{ assert_eq!(YsConsumer::ys_Word(value),value); }}
    for value in [0.0,-0.0,f64::INFINITY,f64::NAN] {{
        assert_eq!(YsConsumer::ys_Scalar(value).to_bits(),value.to_bits());
    }}
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for optimize in ["0", "3"] {
        let exe = root.join(format!("probe-{optimize}{}", std::env::consts::EXE_SUFFIX));
        let built = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "-C",
                &format!("opt-level={optimize}"),
            ])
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
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn record_factory_rejects_out_of_subset_layouts() {
    for source in [
        "public record R(string Value);",
        "public record R(i32 Value) { public static R Create(ref i32 x) => new R(x); }",
        "public record R(i32 Value) { public static R Create(i32 x) => new R(Value); }",
        "public record R(i32 Value) { public static R Create(i32 x) { return new R(x); } }",
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "R.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn factory_parameter_can_shadow_a_component_without_an_implicit_receiver() {
    let source =
        "public record R(i32 Value) { public static R Create(i32 Value) => new R(Value); }";
    let generated = lower_project(&[NativeSource {
        name: "R.ys",
        text: source,
    }])
    .unwrap();
    assert!(generated.code.contains("YsR::new(v_Value)"));
}

#[test]
fn private_record_factory_is_not_a_public_static_receiver() {
    let source =
        "public record Hidden(i32 Value) { private static Hidden Create(i32 x) => new Hidden(x); }";
    let consumer =
        "public sealed class Consumer { public static Hidden Read(i32 x) => Hidden.Create(x); }";
    assert!(
        lower_project(&[
            NativeSource {
                name: "Hidden.ys",
                text: source
            },
            NativeSource {
                name: "Consumer.ys",
                text: consumer
            },
        ])
        .is_err()
    );
}

#[test]
fn record_factory_can_call_shared_graphics_without_an_adapter() {
    let source = r#"
using Yog.Graphics;
public record Channels(f32 Red, f32 Green, f32 Blue) {
    public static Channels Decode(u8 packed) => new Channels(
        Rgb332.Red(packed), Rgb332.Green(packed), Rgb332.Blue(packed));
}
"#;
    let generated = lower_project(&[NativeSource {
        name: "Channels.ys",
        text: source,
    }])
    .unwrap();
    assert!(generated.code.contains("pub fn ys_Decode(v_packed: u8)"));
    assert!(generated.requires_sdk());
    assert_eq!(
        generated
            .code
            .matches("::yog_api::graphics::Rgb332(")
            .count(),
        3
    );
    assert!(generated.code.contains("#[inline]\npub fn ys_Decode"));
}

#[test]
fn record_factory_real_jvm_preserves_unsigned_and_value_semantics() {
    let Some(result) = support::run(
        &[("Pixel.ys", RECORD), ("Consumer.ys", CONSUMER)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for (int p=0; p<256; p++) {
                var pixel=t.ConsumerScript.Consumer.Read(p);
                if (pixel.Red()!=p || pixel.Green()!=1.0f || pixel.Blue()!=2.0f
                    || pixel.Shade(0.5f)!=p*0.5f) return "pixel";
            }
            for (long x : new long[]{0,-1L,Long.MIN_VALUE})
                if (t.ConsumerScript.Consumer.Word(x)!=x) return "word";
            for (double x : new double[]{0.0,-0.0,Double.POSITIVE_INFINITY,Double.NaN})
                if (Double.doubleToLongBits(t.ConsumerScript.Consumer.Scalar(x))
                    != Double.doubleToLongBits(x)) return "scalar";
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
