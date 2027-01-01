//! Every view uses the SDK's real frame loan, not an authored copy.
mod support;
use std::cell::RefCell;
use yog_api::{gfx_draw2d::Canvas2D, graphics::Vec2};
use yog_script_build::native::{NativeSource, lower_project};

#[allow(clippy::unused_unit)]
mod generated {
    include!("fixtures/native_sdk_canvas.g.rs");
}

const VIEW: &str = r#"
using System.Numerics;
using Yog.Graphics;
mod Painter {
    private static void Visit(Vector2 min, Vector2 max, Action<Vector2,Vector2> draw) {
        draw(min, max);
    }
    public static void Paint(in ICanvas2D target, Vector2 origin, string text) {
        let width = target.Measure(text);
        Visit(origin, origin + new Vector2(width, (f32)9.0),
            (min, max) => target.Fill(min, max, 0xff010203));
        target.Text(text, origin, (f32)1.0, 0xffffffff);
    }
}
"#;

#[test]
fn canvas_uses_shared_sdk_trait() {
    let output = lower_project(&[NativeSource {
        name: "Painter.ys",
        text: VIEW,
    }])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.requires_sdk(), "{}", output.code);
    assert!(
        output.code.contains("&dyn ::yog_api::gfx_draw2d::Canvas2D"),
        "{}",
        output.code
    );
    assert!(!output.code.contains("pub trait"), "{}", output.code);
    assert!(
        output.code.contains("|v_min:") && !output.code.contains("Box<"),
        "{}",
        output.code
    );
    assert_eq!(
        output.code.trim_end(),
        include_str!("fixtures/native_sdk_canvas.g.rs").trim_end()
    );
    for src in [
        VIEW.replace("using Yog.Graphics;", "")
            .replace("in ICanvas2D", "in Yog.Graphics.ICanvas2D"),
        VIEW.replace(
            "using Yog.Graphics;",
            "using Canvas = Yog.Graphics.ICanvas2D;",
        )
        .replace("in ICanvas2D", "in Canvas"),
    ] {
        let code = lower_project(&[NativeSource {
            name: "Painter.ys",
            text: &src,
        }])
        .unwrap()
        .code;
        assert!(
            code.contains("&dyn ::yog_api::gfx_draw2d::Canvas2D"),
            "{code}"
        );
    }
}

#[derive(Debug, PartialEq)]
enum Command {
    Measure(String),
    Fill(Vec2, Vec2, u32),
    Text(String, Vec2, f32, u32),
}
#[derive(Default)]
struct Recorder(RefCell<Vec<Command>>);
impl Canvas2D for Recorder {
    fn fill(&self, min: Vec2, max: Vec2, color: u32) {
        self.0.borrow_mut().push(Command::Fill(min, max, color));
    }
    fn measure(&self, text: &str) -> f32 {
        self.0.borrow_mut().push(Command::Measure(text.to_owned()));
        text.chars().count() as f32 * 3.0
    }
    fn text(&self, text: &str, at: Vec2, scale: f32, color: u32) {
        self.0
            .borrow_mut()
            .push(Command::Text(text.to_owned(), at, scale, color));
    }
}

#[test]
fn shared_canvas_executes_native_frame_commands() {
    for x in -256..256 {
        let rec = Recorder::default();
        let origin = Vec2::new(x as f32, -x as f32);
        generated::ys_Paint(&rec, origin, "тест");
        assert_eq!(
            rec.0.into_inner(),
            [
                Command::Measure("тест".to_owned()),
                Command::Fill(origin, origin + Vec2::new(12.0, 9.0), 0xff010203),
                Command::Text("тест".to_owned(), origin, 1.0, 0xffffffff),
            ]
        );
    }
}

#[test]
fn sdk_loan_does_not_escape_or_resolve_to_an_authored_namesake() {
    for src in [
        "using Yog.Graphics; mod Bad { public static ICanvas2D Leak(in ICanvas2D t) => t; }",
        "using Yog.Graphics; mod Bad { public static f32 Measure(ICanvas2D t) => t.Measure(\"x\"); }",
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Bad.ys",
                text: src
            }])
            .is_err()
        );
    }
    let output = lower_project(&[
        NativeSource {
            name: "ICanvas2D.ys",
            text: "namespace Other; public interface ICanvas2D { readonly i32 Read(); }",
        },
        NativeSource {
            name: "Read.ys",
            text: "mod Reader { public static i32 Read(in Other.ICanvas2D t) => t.Read(); }",
        },
    ])
    .unwrap();
    assert!(output.code.contains("&dyn YsICanvas2D"));
    assert!(!output.code.contains("::yog_api::gfx_draw2d::Canvas2D"));
}

#[test]
fn shared_canvas_uses_the_generated_jvm_library_contract() {
    // The host implements the real bundled Java contract, not a local YS
    // declaration. Check command order and arguments for every frame.
    let expression = r#"new java.util.function.Supplier<Integer>() {
        public Integer get() {
            for (int x = -256; x < 256; x++) {
                final int at = x;
                final int[] count = {0};
                var canvas = new dev.yog.script.yog.graphics.ICanvas2D() {
                    public float Measure(String text) {
                        if (count[0]++ != 0 || !text.equals("тест")) throw new AssertionError("measure");
                        return 12;
                    }
                    public void Fill(dev.yog.script.numerics.Vector2 min, dev.yog.script.numerics.Vector2 max, long color) {
                        if (count[0]++ != 1 || min.X != at || min.Y != -at || max.X != at + 12 || max.Y != -at + 9 || color != 0xff010203L) throw new AssertionError("fill");
                    }
                    public void Text(String text, dev.yog.script.numerics.Vector2 pos, float scale, long color) {
                        if (count[0]++ != 2 || pos.X != at || pos.Y != -at || scale != 1 || color != 0xffffffffL || !text.equals("тест")) throw new AssertionError("text");
                    }
                };
                t.PainterScript.Painter.Paint(canvas, new dev.yog.script.numerics.Vector2(at, -at), "тест");
                if (count[0] != 3) throw new AssertionError("count");
            }
            return 512;
        }
    }.get()"#;
    let Some(actual) = support::run(&[("Painter.ys", VIEW)], expression) else {
        return;
    };
    assert_eq!(actual, "512");
}
