//! Shared graphics contracts resolve to the SDK and the actual JVM API.
mod support;
use yog_script_build::native::lower;

const SOURCE: &str = r#"
using Yog.Graphics;
public sealed class PackedColor {
    public static f32 Red(u8 packed) => Rgb332.Red(packed);
    public static f32 Green(u8 packed) => Rgb332.Green(packed);
    public static f32 Blue(u8 packed) => Rgb332.Blue(packed);
}
"#;

#[test]
fn native_rgb332_links_the_shared_graphics_api() {
    let checked = yog_script_analyze::check("PackedColor.ys", SOURCE);
    assert!(checked.types.library_native_static("Rgb332"));
    let generated = lower("PackedColor.ys", SOURCE).unwrap_or_else(|e| panic!("{e:#?}"));
    for channel in ["red", "green", "blue"] {
        assert!(
            generated.code.contains("::yog_api::graphics::Rgb332(")
                && generated.code.contains(&format!(".{channel}()")),
            "{}",
            generated.code
        );
    }
    assert_eq!(
        generated
            .code
            .matches("::yog_api::graphics::Rgb332(")
            .count(),
        3
    );
    assert!(generated.providers().is_empty());
    assert!(generated.requires_sdk());
    let white = yog_api::graphics::Rgb332(255);
    assert_eq!([white.red(), white.green(), white.blue()], [255.0; 3]);
}

#[test]
fn authored_rgb332_is_not_a_bundled_intrinsic() {
    let shadow = "public sealed class Rgb332 { public static f32 Red(u8 x) => 999.0f32; }";
    let other = yog_script_analyze::declarations("Rgb332.ys", shadow, Default::default());
    let others = [other.as_slice()];
    let checked = yog_script_analyze::check_in(
        "Probe.ys",
        "public sealed class Probe { public static f32 Red(u8 x) => Rgb332.Red(x); }",
        yog_script_analyze::Env {
            others: &others,
            ..Default::default()
        },
    );
    assert!(!checked.types.library_native_static("Rgb332"));
}

#[test]
fn real_jvm_matches_all_packed_binary32_channels() {
    let Some(result) = support::run(
        &[("PackedColor.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var codec = dev.yog.script.Type.Of(dev.yog.script.yog.graphics.Rgb332.class);
            var byteType = dev.yog.script.Type.Of(dev.yog.script.host.Byte.class);
            var red = codec.GetMethod("Red", new dev.yog.script.Type[]{byteType});
            var green = codec.GetMethod("Green", new dev.yog.script.Type[]{byteType});
            var blue = codec.GetMethod("Blue", new dev.yog.script.Type[]{byteType});
            if (red == null || green == null || blue == null) return "missing reflection";
            for (int p = 0; p < 256; p++) {
                float[] expected = {(p / 32) * 255.0f / 7.0f,
                    (p / 4 % 8) * 255.0f / 7.0f, (p % 4) * 255.0f / 3.0f};
                float[] actual = {t.PackedColorScript.PackedColor.Red(p),
                    t.PackedColorScript.PackedColor.Green(p), t.PackedColorScript.PackedColor.Blue(p)};
                float[] reflected = {(Float) red.Invoke(null,new Object[]{p}),
                    (Float) green.Invoke(null,new Object[]{p}),(Float) blue.Invoke(null,new Object[]{p})};
                for (int i = 0; i < 3; i++)
                    if (Float.floatToRawIntBits(expected[i]) != Float.floatToRawIntBits(actual[i])
                        || Float.floatToRawIntBits(expected[i]) != Float.floatToRawIntBits(reflected[i]))
                        throw new AssertionError(p + ":" + i);
            }
            return "PASS";
        }).get()
        "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
