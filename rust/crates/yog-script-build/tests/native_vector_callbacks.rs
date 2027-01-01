//! Typed numerical values can pass through synchronous nonescaping callbacks.
mod support;
use yog_api::graphics::{Vec2, Vec3};
use yog_script_build::native::lower;

// Exact generated code is intentionally not hand-formatted.
#[expect(clippy::needless_return, clippy::double_parens, clippy::unused_unit)]
mod generated {
    include!("fixtures/native_vector_callbacks.g.rs");
}

const SOURCE: &str = r#"
using System.Numerics;
public readonly struct Viewport(Vector2 origin) {
    public Vector2 Origin = origin;
    public void Visit(Vector2 offset, Action<Vector2> callback) {
        callback(Origin + offset);
        callback(Origin);
    }
    public Vector3 Map(Func<Vector2,Vector3> callback) => callback(Origin);
}
"#;

#[test]
fn vector_callback_signatures_use_sdk_value_carriers() {
    let output = lower("Viewport.ys", SOURCE).unwrap_or_else(|e| panic!("{e:#?}"));
    if std::env::var_os("YOG_UPDATE_VECTOR_CALLBACK_FIXTURE").is_some() {
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/native_vector_callbacks.g.rs"
            ),
            format!("{}\n", output.code.trim_end()),
        )
        .unwrap();
    } else {
        assert_eq!(
            output.code.trim_end(),
            include_str!("fixtures/native_vector_callbacks.g.rs").trim_end()
        );
    }
    assert!(output.requires_sdk());
    assert!(
        output
            .code
            .contains("FnMut(::yog_api::graphics::Vec2) -> ()")
    );
    assert!(
        output
            .code
            .contains("FnMut(::yog_api::graphics::Vec2) -> ::yog_api::graphics::Vec3")
    );
    assert!(!output.code.contains("Box<"));
}

#[test]
fn vector_callback_native_executes_exact_value_carriers() {
    let same = |a: f32, b: f32| {
        assert!(a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan());
    };
    let mut random = 0x243f6a88u32;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        f32::from_bits(random)
    };
    for _ in 0..65536 {
        let origin = Vec2::new(next(), next());
        let delta = Vec2::new(next(), next());
        let viewport = generated::YsViewport::new(origin);
        same(viewport.ys_Origin().x, origin.x);
        same(viewport.ys_Origin().y, origin.y);
        let mut count = 0;
        viewport.ys_Visit(delta, |point| {
            let expected = if count == 0 { origin + delta } else { origin };
            same(point.x, expected.x);
            same(point.y, expected.y);
            count += 1;
        });
        assert_eq!(count, 2);
        let mapped = viewport.ys_Map(|point| Vec3::new(point.x, point.y, 7.0));
        same(mapped.x, origin.x);
        same(mapped.y, origin.y);
        same(mapped.z, 7.0);
    }
}

#[test]
fn vector_callback_values_match_real_jvm() {
    let Some(result) = support::run(
        &[("Viewport.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for (int i=0;i<4096;i++) {
                final float x=i, y=-i;
                var origin=new dev.yog.script.numerics.Vector2(x,y);
                var view=new t.ViewportScript.Viewport(origin);
                int[] count={0};
                view.Visit(new dev.yog.script.numerics.Vector2(2,3), point -> {
                    int n=count[0]++;
                    if (point.X != (n==0?x+2:x) || point.Y != (n==0?y+3:y))
                        throw new AssertionError("visit");
                });
                if(count[0]!=2) return "count";
                var mapped=view.Map(p -> new dev.yog.script.numerics.Vector3(p.X,p.Y,7));
                if(mapped.X!=x || mapped.Y!=y || mapped.Z!=7) return "map";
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
fn vector_callback_works_in_classes_and_stateless_modules_with_text() {
    for source in [
        r#"using System.Numerics;
        public sealed class Visitor {
            public void Visit(string label, Vector2 p, Action<Vector2> callback) {
                if (label == "visit") { callback(p); }
            }
        }"#,
        r#"using System.Numerics;
        mod Visitor {
            public static void Visit(string label, Vector2 p, Action<Vector2> callback) {
                if (label == "visit") { callback(p); }
            }
        }"#,
    ] {
        let output = lower("Visitor.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
        assert!(output.requires_sdk());
        assert!(output.code.contains("v_label: &str"), "{}", output.code);
        assert!(
            output
                .code
                .contains("FnMut(::yog_api::graphics::Vec2) -> ()")
        );
    }
}
