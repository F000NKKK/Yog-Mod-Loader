//! Frame-scoped borrowed host interfaces carry numerical values and text.
mod support;
use std::cell::RefCell;
use yog_api::graphics::Vec2;

#[allow(
    dead_code,
    clippy::new_without_default,
    clippy::double_parens,
    clippy::unused_unit
)]
mod generated {
    include!("fixtures/native_scoped_render_contract.g.rs");
}

use yog_script_build::native::{NativeSource, lower_project};

const CONTRACT: &str = r#"
using System.Numerics;
public interface IRenderTarget {
    readonly void Fill(Vector2 min, Vector2 max, u32 color);
    readonly f32 Measure(string text);
    readonly void Text(string text, Vector2 at, f32 scale, u32 color);
}
"#;
const VIEW: &str = r#"
using System.Numerics;
public sealed class View {
    public static void Paint(in IRenderTarget target, Vector2 origin, string text) {
        let w = target.Measure(text);
        target.Fill(origin, origin + new Vector2(w, (f32)9.0), 0xff010203);
        target.Text(text, origin, (f32)1.0, 0xffffffff);
    }
}
"#;
#[test]
fn scoped_render_contract_lowers_native() {
    let output = lower_project(&[
        NativeSource {
            name: "IRenderTarget.ys",
            text: CONTRACT,
        },
        NativeSource {
            name: "View.ys",
            text: VIEW,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.requires_sdk(), "{}", output.code);
    assert!(
        output.code.contains("&dyn YsIRenderTarget"),
        "{}",
        output.code
    );
    assert!(
        output.code.contains("::yog_api::graphics::Vec2"),
        "{}",
        output.code
    );
    assert!(output.code.contains("&str"), "{}", output.code);
    assert!(!output.code.contains("Box<"), "{}", output.code);
    assert_eq!(
        output.code.trim_end(),
        include_str!("fixtures/native_scoped_render_contract.g.rs").trim_end()
    );
}

#[derive(Debug, PartialEq)]
enum Command {
    Measure(String),
    Fill(Vec2, Vec2, u32),
    Text(String, Vec2, f32, u32),
}

#[derive(Default)]
struct Recorder(RefCell<Vec<Command>>);

impl generated::YsIRenderTarget for Recorder {
    fn __yog_interface_4f776e28224952656e646572546172676574222c205b5d293a3a46696c6c3c303e285b4f776e282253797374656d2e4e756d65726963732e566563746f7232222c205b5d292c204f776e282253797374656d2e4e756d65726963732e566563746f7232222c205b5d292c205533325d2c5b4e6f6e652c204e6f6e652c204e6f6e655d293a566f6964(
        &self,
        min: Vec2,
        max: Vec2,
        color: u32,
    ) {
        self.0.borrow_mut().push(Command::Fill(min, max, color));
    }
    fn __yog_interface_4f776e28224952656e646572546172676574222c205b5d293a3a4d6561737572653c303e285b537472696e675d2c5b4e6f6e655d293a463332(
        &self,
        text: &str,
    ) -> f32 {
        self.0.borrow_mut().push(Command::Measure(text.to_owned()));
        text.chars().count() as f32 * 3.0
    }
    fn __yog_interface_4f776e28224952656e646572546172676574222c205b5d293a3a546578743c303e285b537472696e672c204f776e282253797374656d2e4e756d65726963732e566563746f7232222c205b5d292c204633322c205533325d2c5b4e6f6e652c204e6f6e652c204e6f6e652c204e6f6e655d293a566f6964(
        &self,
        text: &str,
        at: Vec2,
        scale: f32,
        color: u32,
    ) {
        self.0
            .borrow_mut()
            .push(Command::Text(text.to_owned(), at, scale, color));
    }
}

#[test]
fn scoped_canvas_uses_real_native_sdk_carriers_and_order() {
    for x in -256..256 {
        let rec = Recorder::default();
        let origin = Vec2::new(x as f32, -x as f32);
        generated::YsView::ys_Paint(&rec, origin, "тест");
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
fn scoped_interface_does_not_authorize_mutation_or_escape() {
    let contract = NativeSource {
        name: "IRenderTarget.ys",
        text: "public interface IRenderTarget { void Fill(); }",
    };
    for text in [
        "public sealed class View { public static void Paint(in IRenderTarget target) { target.Fill(); } }",
        "public sealed class View { public static IRenderTarget Leak(in IRenderTarget target) => target; }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: contract.name,
                    text: contract.text
                },
                NativeSource {
                    name: "View.ys",
                    text
                }
            ])
            .is_err(),
            "{text}"
        );
    }
}

#[test]
fn scoped_canvas_executes_same_commands_on_real_jvm() {
    let Some(result) = support::run(
        &[("IRenderTarget.ys", CONTRACT), ("View.ys", VIEW)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for (int i=-256; i<256; i++) {
                final var origin = new dev.yog.script.numerics.Vector2(i,-i);
                int[] stage = {0};
                var contract = t.IRenderTargetScript.IRenderTarget.class;
                var target = (t.IRenderTargetScript.IRenderTarget)java.lang.reflect.Proxy.newProxyInstance(
                    contract.getClassLoader(), new Class<?>[]{contract}, (proxy, method, args) -> {
                        int n=stage[0]++;
                        if(n==0 && args.length==1 && "тест".equals(args[0])) return 12.0f;
                        if(n==1 && args.length==3 && args[0] instanceof dev.yog.script.numerics.Vector2 pos
                            && args[1] instanceof dev.yog.script.numerics.Vector2 b && pos.X==origin.X && pos.Y==origin.Y
                            && b.X==origin.X+12 && b.Y==origin.Y+9 && ((Long)args[2])==4278256131L) return null;
                        if(n==2 && args.length==4 && "тест".equals(args[0])
                            && args[1] instanceof dev.yog.script.numerics.Vector2 pos && pos.X==origin.X && pos.Y==origin.Y
                            && ((Float)args[2])==1.0f && ((Long)args[3])==4294967295L) return null;
                        throw new AssertionError(method + " " + n + " " + java.util.Arrays.toString(args));
                    });
                t.ViewScript.View.Paint(target, origin, "тест");
                if(stage[0]!=3) return "count";
            }
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
