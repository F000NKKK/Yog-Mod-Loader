//! Shared world drawing contract: the generated view borrows the actual SDK trait.
mod support;
use std::cell::RefCell;
use yog_api::{gfx_gl::WorldSurface, graphics::Vec3};
use yog_script_build::native::{NativeSource, lower_project};

#[expect(
    clippy::unused_unit,
    reason = "the generated signature retains the explicit void result"
)]
mod generated {
    include!("fixtures/native_world_surface.g.rs");
}

const VIEW: &str = include_str!("fixtures/native_world_surface.ys");

fn lower(text: &str) -> String {
    let output = lower_project(&[NativeSource {
        name: "Surface.ys",
        text,
    }])
    .unwrap();
    assert!(output.requires_sdk(), "{}", output.code);
    output.code
}

#[test]
fn view_uses_canonical_world_surface_contract() {
    let code = lower(VIEW);
    assert_eq!(
        code.trim_end(),
        include_str!("fixtures/native_world_surface.g.rs").trim_end()
    );
    for src in [
        VIEW.replace("using Yog.Graphics;", "")
            .replace("in IWorldSurface", "in Yog.Graphics.IWorldSurface"),
        VIEW.replace(
            "using Yog.Graphics;",
            "using Target = Yog.Graphics.IWorldSurface;",
        )
        .replace("in IWorldSurface", "in Target"),
    ] {
        let code = lower(&src);
        assert!(code.contains("&dyn ::yog_api::gfx_gl::WorldSurface"));
        assert!(!code.contains("pub trait"));
    }
}

#[derive(Default)]
struct Recorder(RefCell<Vec<[Vec3; 3]>>);

impl WorldSurface for Recorder {
    fn draw(&self, origin: Vec3, right: Vec3, up: Vec3) {
        self.0.borrow_mut().push([origin, right, up]);
    }
}

#[test]
fn actual_generated_view_forwards_world_vectors_without_handles() {
    let target = Recorder::default();
    for x in -256..256 {
        let origin = Vec3::new(x as f32, -0.5, 1.25);
        let right = Vec3::new(0.0, 0.0, x as f32);
        let up = Vec3::new(0.0, 4.0, 0.0);
        let view = generated::YsSurface::new(origin, right, up);
        assert_eq!(
            [view.ys_Origin(), view.ys_Right(), view.ys_Up()],
            [origin, right, up]
        );
        view.ys_Draw(&target);
        assert_eq!(target.0.borrow_mut().pop(), Some([origin, right, up]));
    }
    assert!(target.0.borrow().is_empty());
}

#[test]
fn native_world_surface_cannot_escape_frame_loan() {
    for text in [
        "using Yog.Graphics; mod Bad { public static IWorldSurface Leak(in IWorldSurface target) => target; }",
        "using Yog.Graphics; public readonly struct Bad(i32 x) { public readonly i32 X = x; public readonly IWorldSurface Leak(in IWorldSurface target) => target; }",
        "using System.Numerics; using Yog.Graphics; public readonly struct Bad(Vector3 at) { public readonly Vector3 At = at; public readonly void Draw(IWorldSurface target) => target.Draw(At, At, At); }",
        "using System.Numerics; using Yog.Graphics; mod Bad { public static void Draw(IWorldSurface target, Vector3 at) => target.Draw(at, at, at); }",
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Bad.ys",
                text
            }])
            .is_err()
        );
    }
}

#[test]
fn generated_jvm_view_uses_the_same_contract() {
    let expression = r#"new java.util.function.Supplier<Integer>() {
        public Integer get() {
            for (int x = -256; x < 256; x++) {
                final int at = x;
                final int[] count = {0};
                var target = new dev.yog.script.yog.graphics.IWorldSurface() {
                    public void Draw(dev.yog.script.numerics.Vector3 origin,
                        dev.yog.script.numerics.Vector3 right, dev.yog.script.numerics.Vector3 up) {
                        if (count[0]++ != 0 || origin.X != at || origin.Y != -0.5f || origin.Z != 1.25f ||
                            right.X != 0 || right.Y != 0 || right.Z != at ||
                            up.X != 0 || up.Y != 4 || up.Z != 0) throw new AssertionError("world vectors");
                    }
                };
                new t.SurfaceScript.Surface(
                    new dev.yog.script.numerics.Vector3(at, -0.5f, 1.25f),
                    new dev.yog.script.numerics.Vector3(0, 0, at),
                    new dev.yog.script.numerics.Vector3(0, 4, 0)).Draw(target);
                if (count[0] != 1) throw new AssertionError("draw count");
            }
            return 512;
        }
    }.get()"#;
    let Some(actual) = support::run(&[("Surface.ys", VIEW)], expression) else {
        return;
    };
    assert_eq!(actual, "512");
}
