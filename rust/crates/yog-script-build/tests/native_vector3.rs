//! Shared System.Numerics values are lowered to the native graphics SDK.
mod support;
use yog_script_build::native::lower;

// Compiled by Cargo against the real SDK, not a local imitation of Vec2/3.
// The lowering test below compares this fixture with fresh generation.
#[allow(
    clippy::new_without_default,
    clippy::needless_return,
    clippy::double_parens,
    dead_code
)]
mod generated {
    include!("fixtures/native_vectors.g.rs");
}

#[allow(
    clippy::new_without_default,
    clippy::needless_return,
    clippy::double_parens,
    dead_code
)]
mod generated_storage {
    include!("fixtures/native_vector_storage.g.rs");
}

#[allow(
    clippy::new_without_default,
    clippy::needless_return,
    clippy::double_parens,
    clippy::unused_unit,
    dead_code
)]
mod generated_class {
    include!("fixtures/native_vector_class.g.rs");
}

const SOURCE: &str = r#"
using System.Numerics;
public sealed class VectorProbe {
    public static f32 Plane(f32 ax, f32 ay, f32 bx, f32 by, f32 divisor) {
        let a = new Vector2(ax, ay);
        let b = new Vector2(bx, by);
        let c = (a - b) / divisor;
        return Vector2.Dot(c, -a) + c.LengthSquared();
    }
    public static f32 Dot(f32 ax, f32 ay, f32 az, f32 bx, f32 by, f32 bz) {
        let a = new Vector3(ax, ay, az);
        let b = new Vector3(bx, by, bz);
        return Vector3.Dot(a, b);
    }
    public static f32 CrossX(f32 ax, f32 ay, f32 az, f32 bx, f32 by, f32 bz) {
        let cross = Vector3.Cross(new Vector3(ax,ay,az), new Vector3(bx,by,bz));
        return cross.X;
    }
    public static f32 CrossY(f32 ax, f32 ay, f32 az, f32 bx, f32 by, f32 bz) =>
        Vector3.Cross(new Vector3(ax,ay,az), new Vector3(bx,by,bz)).Y;
    public static f32 CrossZ(f32 ax, f32 ay, f32 az, f32 bx, f32 by, f32 bz) =>
        Vector3.Cross(new Vector3(ax,ay,az), new Vector3(bx,by,bz)).Z;
    public static f32 Length(f32 x, f32 y, f32 z) => new Vector3(x,y,z).Length();
    public static f32 LengthSquared(f32 x, f32 y, f32 z) => new Vector3(x,y,z).LengthSquared();
    public static f32 Divide(f32 x, f32 y, f32 z, f32 divisor) => (new Vector3(x,y,z) / divisor).Y;
    public static f32 Scale(f32 x, f32 y, f32 z, f32 factor) => (new Vector3(x,y,z) * factor).X;
    public static f32 Negate(f32 x, f32 y, f32 z) => (-new Vector3(x,y,z)).Z;
    public static f32 Add(f32 ax,f32 ay,f32 az,f32 bx,f32 by,f32 bz) =>
        (new Vector3(ax,ay,az) + new Vector3(bx,by,bz)).X;
    public static f32 Difference(f32 ax, f32 ay, f32 az, f32 bx, f32 by, f32 bz) {
        let a = new Vector3(ax, ay, az);
        let b = new Vector3(bx, by, bz);
        let c = a - b;
        return c.Z;
    }
}
"#;

#[test]
fn same_native_sdk_value_and_binary32_operations() {
    let generated = lower("VectorProbe.ys", SOURCE).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.requires_sdk());
    let code = generated.code;
    if std::env::var_os("YOG_UPDATE_VECTOR_FIXTURE").is_some() {
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/native_vectors.g.rs"
            ),
            format!("{}\n", code.trim_end()),
        )
        .unwrap();
    } else {
        assert_eq!(
            code.trim_end(),
            include_str!("fixtures/native_vectors.g.rs").trim_end()
        );
    }

    for operation in [
        "::yog_api::graphics::Vec2::new",
        "::yog_api::graphics::Vec3::new",
        ".dot(",
        ".cross(",
        ".length()",
        ".length_squared()",
    ] {
        assert!(code.contains(operation), "{code}");
    }
    assert!(code.contains("(v_a - v_b)"), "{code}");
    assert!(!code.contains("Box<"));
    assert!(!code.contains("Vec<"));
    // Verify the shared Rust geometry directly against the authored formulas.
    let mut random = 0x594f475343617374u64;
    let mut values = vec![
        0.0f32,
        -0.0,
        f32::MIN_POSITIVE,
        f32::from_bits(1),
        f32::MAX,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ];
    for _ in 0..65536 {
        random = random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        values.push(f32::from_bits(random as u32));
    }
    let same = |a: f32, b: f32| {
        assert!(
            a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan(),
            "{a:?} != {b:?}"
        )
    };
    use generated::YsVectorProbe as Probe;
    for i in 0..values.len() {
        let get = |j| values[(i + j) % values.len()];
        let (ax, ay, az, bx, by, bz) = (get(0), get(7), get(53), get(19), get(3), get(15));
        let x = (ax - bx) / az;
        let y = (ay - by) / az;
        same(
            Probe::ys_Plane(ax, ay, bx, by, az),
            x * -ax + y * -ay + (x * x + y * y),
        );
        same(
            Probe::ys_Dot(ax, ay, az, bx, by, bz),
            ax * bx + ay * by + az * bz,
        );
        same(Probe::ys_CrossX(ax, ay, az, bx, by, bz), ay * bz - az * by);
        same(Probe::ys_CrossY(ax, ay, az, bx, by, bz), az * bx - ax * bz);
        same(Probe::ys_CrossZ(ax, ay, az, bx, by, bz), ax * by - ay * bx);
        same(
            Probe::ys_LengthSquared(ax, ay, az),
            ax * ax + ay * ay + az * az,
        );
        same(
            Probe::ys_Length(ax, ay, az),
            ((ax * ax + ay * ay + az * az) as f64).sqrt() as f32,
        );
        same(Probe::ys_Difference(ax, ay, az, bx, by, bz), az - bz);
        same(Probe::ys_Divide(ax, ay, az, bx), ay / bx);
        same(Probe::ys_Scale(ax, ay, az, by), ax * by);
        same(Probe::ys_Negate(ax, ay, az), -az);
        same(Probe::ys_Add(ax, ay, az, bx, by, bz), ax + bx);
    }
}

#[test]
fn jvm_vectors_preserve_the_authored_formula_and_ieee_edges() {
    let Some(result) = support::run(
        &[("VectorProbe.ys", SOURCE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            class Probe {
                void same(float a, float b) {
                    if(Float.floatToRawIntBits(a)!=Float.floatToRawIntBits(b) && !(Float.isNaN(a)&&Float.isNaN(b)))
                        throw new AssertionError(a+" != "+b);
                }
                void test(float ax,float ay,float az,float bx,float by,float bz) {
                    var x=(ax-bx)/az;
                    var y=(ay-by)/az;
                    same(t.VectorProbeScript.VectorProbe.Plane(ax,ay,bx,by,az),x*(-ax)+y*(-ay)+(x*x+y*y));
                    same(t.VectorProbeScript.VectorProbe.Dot(ax,ay,az,bx,by,bz),ax*bx+ay*by+az*bz);
                    same(t.VectorProbeScript.VectorProbe.CrossX(ax,ay,az,bx,by,bz),ay*bz-az*by);
                    same(t.VectorProbeScript.VectorProbe.CrossY(ax,ay,az,bx,by,bz),az*bx-ax*bz);
                    same(t.VectorProbeScript.VectorProbe.CrossZ(ax,ay,az,bx,by,bz),ax*by-ay*bx);
                    same(t.VectorProbeScript.VectorProbe.LengthSquared(ax,ay,az),ax*ax+ay*ay+az*az);
                    same(t.VectorProbeScript.VectorProbe.Length(ax,ay,az),(float)java.lang.Math.sqrt(ax*ax+ay*ay+az*az));
                    same(t.VectorProbeScript.VectorProbe.Difference(ax,ay,az,bx,by,bz),az-bz);
                    same(t.VectorProbeScript.VectorProbe.Divide(ax,ay,az,bx),ay/bx);
                    same(t.VectorProbeScript.VectorProbe.Scale(ax,ay,az,by),ax*by);
                    same(t.VectorProbeScript.VectorProbe.Negate(ax,ay,az),-az);
                    same(t.VectorProbeScript.VectorProbe.Add(ax,ay,az,bx,by,bz),ax+bx);
                }
            }
            var p=new Probe();
            float[] values=new float[65544];
            float[] edge={0f,-0f,Float.MIN_NORMAL,Float.MIN_VALUE,Float.MAX_VALUE,Float.POSITIVE_INFINITY,Float.NEGATIVE_INFINITY,Float.NaN};
            System.arraycopy(edge,0,values,0,edge.length);
            long random=0x594f475343617374L;
            for(int i=edge.length;i<values.length;i++) {
               random=random*6364136223846793005L+1442695040888963407L;
               values[i]=Float.intBitsToFloat((int)random);
            }
            for(int i=0;i<values.length;i++) {
              p.test(values[i], values[(i+7)%values.length],values[(i+53)%values.length],values[(i+19)%values.length],values[(i+3)%values.length],values[(i+15)%values.length]);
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
fn authored_vector_is_not_a_bundled_contract_and_vector_abi_stays_closed() {
    let shadow = "public sealed class Vector3 { public f32 X = 9.0f32; }";
    let other = yog_script_analyze::declarations("Vector3.ys", shadow, Default::default());
    let others = [other.as_slice()];
    let checked = yog_script_analyze::check_in(
        "Probe.ys",
        "public sealed class Probe { public static f32 X() => new Vector3().X; }",
        yog_script_analyze::Env {
            others: &others,
            ..Default::default()
        },
    );
    assert!(!checked.types.library_native_static("Vector3"));
    for source in [
        "using System.Numerics; public sealed class Probe { private readonly Vector3 v; public Probe(Vector3 value) { v = value; } public void Replace(Vector3 value) { v = value; } }",
        "using System.Numerics; public sealed class Probe { public static f32 F() { let v=new Vector3(1.0f32,2.0f32,3.0f32); v=new Vector3(4.0f32,5.0f32,6.0f32); return v.X; } }",
        "using System.Numerics; public sealed class Probe { public static f32 F(ref Vector3 v) => v.X; }",
        "using System.Numerics; public sealed class Probe { public static f32 F(ref Vector2? v) { if(v==null) { return 0.0f32; } return v.X; } }",
        "using System.Numerics; public sealed class Probe { public static f32 F(Vector2? v) => v.X; }",
        "using System.Numerics; public sealed class Probe { public static f32 F() { let mut v=new Vector3(1.0f32,2.0f32,3.0f32); v.X=4.0f32; return v.X; } }",
        "using System.Numerics; public sealed class Probe { public static f32 F() { let v=new Vector3(1.0f32,2.0f32,3.0f32); v.X=4.0f32; return v.X; } }",
    ] {
        assert!(lower("Probe.ys", source).is_err(), "{source}");
    }
}

const STORAGE: &str = r#"
using System.Numerics;
public readonly struct View(Vector2 origin, f32 zoom) {
    public readonly Vector2 Origin = origin;
    public readonly f32 Zoom = zoom;
    public Vector2 Local(Vector2 point) {
        let shifted: Vector2 = point - Origin;
        return shifted / Zoom;
    }
    public static Vector3 Identity(Vector3 value) => value;
}
"#;

const STORAGE_PROBE: &str = r#"
using System.Numerics;
public sealed class ViewProbe {
    public static f32 Run(f32 x, f32 y, f32 scale) {
        let v = new View(new Vector2(x, y), scale);
        return v.Local(new Vector2(y, x)).X + v.Origin.Y;
    }
}
"#;
#[test]
fn readonly_struct_stores_and_returns_checked_vectors() {
    use yog_script_build::native::{NativeSource, lower_project};
    let generated = lower_project(&[
        NativeSource {
            name: "View.ys",
            text: STORAGE,
        },
        NativeSource {
            name: "ViewProbe.ys",
            text: STORAGE_PROBE,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    if std::env::var_os("YOG_UPDATE_VECTOR_FIXTURE").is_some() {
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/native_vector_storage.g.rs"
            ),
            format!("{}\n", generated.code.trim_end()),
        )
        .unwrap();
    } else {
        assert_eq!(
            generated.code.trim_end(),
            include_str!("fixtures/native_vector_storage.g.rs").trim_end()
        );
    }
    assert!(generated.requires_sdk());
    assert!(
        generated
            .code
            .contains("f_Origin: ::yog_api::graphics::Vec2")
    );
    assert!(
        generated
            .code
            .contains("v_point: ::yog_api::graphics::Vec2")
    );
    assert!(generated.code.contains("-> ::yog_api::graphics::Vec2"));
    assert!(generated.code.contains("-> ::yog_api::graphics::Vec3"));
    use generated_storage::{YsView, YsViewProbe};
    use yog_api::graphics::{Vec2, Vec3};
    assert_eq!(std::mem::size_of::<YsView>(), 12);
    let original = YsView::new(Vec2::new(1.0, 7.0), 2.0);
    let copy = original;
    assert_eq!(copy.ys_Local(Vec2::new(5.0, 11.0)), Vec2::new(2.0, 2.0));
    assert_eq!(original.ys_Origin(), Vec2::new(1.0, 7.0));
    assert_eq!(
        YsView::ys_Identity(Vec3::new(5.0, 6.0, 7.0)),
        Vec3::new(5.0, 6.0, 7.0)
    );
    let mut random = 0xa39be758da14u64;
    let mut next = || {
        random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
        f32::from_bits(random as u32)
    };
    for _ in 0..65536 {
        let (x, y, scale) = (next(), next(), next());
        let expected = (y - x) / scale + y;
        let actual = YsViewProbe::ys_Run(x, y, scale);
        assert!(actual.to_bits() == expected.to_bits() || actual.is_nan() && expected.is_nan());
    }
    let Some(result) = support::run(
        &[("View.ys", STORAGE), ("ViewProbe.ys", STORAGE_PROBE)],
        r#"
        ((java.util.function.Supplier<String>)() -> {
            long random = 0xa39be758da14L;
            for (int i=0;i<65536;i++) {
                random = random*6364136223846793005L+1; float x=Float.intBitsToFloat((int)random);
                random = random*6364136223846793005L+1; float y=Float.intBitsToFloat((int)random);
                random = random*6364136223846793005L+1; float scale=Float.intBitsToFloat((int)random);
                float expected=(y-x)/scale+y, actual=t.ViewProbeScript.ViewProbe.Run(x,y,scale);
                if (Float.floatToRawIntBits(actual)!=Float.floatToRawIntBits(expected) && !(Float.isNaN(actual)&&Float.isNaN(expected))) throw new AssertionError(i);
            }
            return "65536";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result.trim(), "65536");
}

const POINTER: &str = r#"
using System.Numerics;
public sealed class Pointer {
    private Vector2 _position;
    public Pointer(Vector2 position) { _position = position; }
    public readonly Vector2 Position() => _position;
    public Vector2 Point => _position;
    public Vector3 Triple => new Vector3(_position.X, _position.Y, _position.X);
    public void Replace(Vector2 position) { this._position = position; }
    public readonly Vector2? TryPosition(bool present) {
        if (present) { return _position; }
        return null;
    }
    public readonly f32 Distance2(Vector2 target) => (target - _position).LengthSquared();
}
"#;

const POINTER_PROBE: &str = r#"
using System.Numerics;
public sealed class PointerProbe {
    public static f32 Run(f32 x, f32 y) {
        let p = new Pointer(new Vector2(x, y));
        return p.Distance2(p.Point * 2.0f32);
    }
    public static f32 Replace(f32 x, f32 y) {
        let mut p = new Pointer(new Vector2(x, y));
        let mut position = p.Position();
        let original = position;
        position = new Vector2(y, x);
        p.Replace(position);
        position = new Vector2(0.0f32, 0.0f32);
        return p.Triple.Y + original.X + position.X;
    }
    public static Vector2? First(Vector2? left, Vector2? right) => left ?? right;
    public static Vector2? Choose(bool first, Vector2? left, Vector2? right) => first ? left : right;
    public static f32? FloatFirst(f32? left, f32? right) => left ?? right;
    public static f32? FloatChoose(bool first, f32? left, f32? right) => first ? left : right;
    public static Vector2 Resolve(Vector2? value, Vector2 fallback) => value ?? fallback;
    public static f32 Narrow(Vector2? value) {
        if (value == null) { return 0.0f32; }
        return value.X;
    }
    public static f32 Optional(f32 x, f32 y, bool present) {
        let p = new Pointer(new Vector2(x, y));
        let point: Vector2? = p.TryPosition(present);
        let value = Resolve(point, new Vector2(y, x));
        return value.X + Narrow(point);
    }
    public static f32 Lift(f32 x, f32 y, bool present) {
        if (present) { return Narrow(new Vector2(x, y)); }
        return Narrow(null);
    }
    public static f32 Full3(System.Numerics.Vector3? value) {
        if (value == null) { return 0.0f32; }
        return value.Z;
    }
    public static f32 Lift3(f32 x, f32 y, bool present) {
        if (present) { return Full3(new Vector3(x, y, x)); }
        return Full3(null);
    }
}
"#;
#[test]
fn classes_accept_store_and_return_vectors_without_record_wrappers() {
    use yog_script_build::native::{NativeSource, lower_project};
    let generated = lower_project(&[
        NativeSource {
            name: "Pointer.ys",
            text: POINTER,
        },
        NativeSource {
            name: "PointerProbe.ys",
            text: POINTER_PROBE,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    if std::env::var_os("YOG_UPDATE_VECTOR_FIXTURE").is_some() {
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/native_vector_class.g.rs"
            ),
            format!("{}\n", generated.code.trim_end()),
        )
        .unwrap();
    } else {
        assert_eq!(
            generated.code.trim_end(),
            include_str!("fixtures/native_vector_class.g.rs").trim_end()
        );
    }
    assert!(generated.requires_sdk());
    assert!(
        generated
            .code
            .contains("f__position: ::yog_api::graphics::Vec2")
    );
    assert!(generated.code.contains("-> ::yog_api::graphics::Vec2"));
    use generated_class::YsPointerProbe;
    let mut random = 0xa39be758da14u64;
    let mut next = || {
        random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
        f32::from_bits(random as u32)
    };
    for i in 0..65536 {
        let (x, y) = (next(), next());
        let dx = x * 2.0 - x;
        let dy = y * 2.0 - y;
        let expected = dx * dx + dy * dy;
        let actual = YsPointerProbe::ys_Run(x, y);
        let point = generated_class::YsPointer::new(yog_api::graphics::Vec2::new(x, y));
        let copy = point.ys_Point();
        let triple = point.ys_Triple();
        assert_eq!(
            [
                copy.x.to_bits(),
                copy.y.to_bits(),
                triple.x.to_bits(),
                triple.y.to_bits(),
                triple.z.to_bits()
            ],
            [
                x.to_bits(),
                y.to_bits(),
                x.to_bits(),
                y.to_bits(),
                x.to_bits()
            ]
        );
        let replacement = YsPointerProbe::ys_Replace(x, y);
        let present = i % 2 == 0;
        let left = (i & 1 == 0).then(|| yog_api::graphics::Vec2::new(x, y));
        let right = (i & 2 == 0).then(|| yog_api::graphics::Vec2::new(y, x));
        let bits = |p: Option<yog_api::graphics::Vec2>| p.map(|v| (v.x.to_bits(), v.y.to_bits()));
        assert_eq!(
            bits(YsPointerProbe::ys_First(left, right)),
            bits(left.or(right))
        );
        assert_eq!(
            bits(YsPointerProbe::ys_Choose(present, left, right)),
            bits(if present { left } else { right })
        );
        let a = left.map(|v| v.x);
        let b = right.map(|v| v.x);
        assert_eq!(
            YsPointerProbe::ys_FloatFirst(a, b).map(f32::to_bits),
            a.or(b).map(f32::to_bits)
        );
        assert_eq!(
            YsPointerProbe::ys_FloatChoose(present, a, b).map(f32::to_bits),
            (if present { a } else { b }).map(f32::to_bits)
        );
        let optional = YsPointerProbe::ys_Optional(x, y, present);
        let optional_expected = if present { x + x } else { y + 0.0 };
        assert!(
            optional.to_bits() == optional_expected.to_bits()
                || optional.is_nan() && optional_expected.is_nan()
        );
        let lift_expected = if present { x } else { 0.0 };
        for lifted in [
            YsPointerProbe::ys_Lift(x, y, present),
            YsPointerProbe::ys_Lift3(x, y, present),
        ] {
            assert!(
                lifted.to_bits() == lift_expected.to_bits()
                    || lifted.is_nan() && lift_expected.is_nan()
            );
        }
        let expected_replacement = x + x + 0.0;
        assert!(
            replacement.to_bits() == expected_replacement.to_bits()
                || replacement.is_nan() && expected_replacement.is_nan()
        );
        assert!(actual.to_bits() == expected.to_bits() || actual.is_nan() && expected.is_nan());
    }
    let Some(result) = support::run(
        &[("Pointer.ys", POINTER), ("PointerProbe.ys", POINTER_PROBE)],
        r#"
        ((java.util.function.Supplier<String>)() -> {
            long random = 0xa39be758da14L;
            for (int i=0;i<65536;i++) {
                random = random*6364136223846793005L+1; float x=Float.intBitsToFloat((int)random);
                random = random*6364136223846793005L+1; float y=Float.intBitsToFloat((int)random);
                float dx=x*2f-x, dy=y*2f-y;
                float expected=dx*dx+dy*dy, actual=t.PointerProbeScript.PointerProbe.Run(x,y);
                float replacement=t.PointerProbeScript.PointerProbe.Replace(x,y), replacementExpected=x+x+0f;
                var pointer = new t.PointerScript.Pointer(new dev.yog.script.numerics.Vector2(x,y));
                var copy = pointer.Point();
                var triple = pointer.Triple();
                if (Float.floatToRawIntBits(copy.X)!=Float.floatToRawIntBits(x) || Float.floatToRawIntBits(copy.Y)!=Float.floatToRawIntBits(y) || Float.floatToRawIntBits(triple.X)!=Float.floatToRawIntBits(x) || Float.floatToRawIntBits(triple.Y)!=Float.floatToRawIntBits(y) || Float.floatToRawIntBits(triple.Z)!=Float.floatToRawIntBits(x)) throw new AssertionError("property "+i);
                copy.X=42f;
                if (Float.floatToRawIntBits(pointer.Point().X)!=Float.floatToRawIntBits(x)) throw new AssertionError("aliased property "+i);
                boolean present=(i&1)==0;
                var left = present ? new dev.yog.script.numerics.Vector2(x,y) : null;
                var right = (i&2)==0 ? new dev.yog.script.numerics.Vector2(y,x) : null;
                var first = t.PointerProbeScript.PointerProbe.First(left,right);
                var choose = t.PointerProbeScript.PointerProbe.Choose(present,left,right);
                var wantFirst = left == null ? right : left;
                var wantChoose = present ? left : right;
                if ((first==null)!=(wantFirst==null) || (choose==null)!=(wantChoose==null)) throw new AssertionError("null state "+i);
                if (first!=null && (Float.floatToRawIntBits(first.X)!=Float.floatToRawIntBits(wantFirst.X) || Float.floatToRawIntBits(first.Y)!=Float.floatToRawIntBits(wantFirst.Y))) throw new AssertionError("first "+i);
                if (choose!=null && (Float.floatToRawIntBits(choose.X)!=Float.floatToRawIntBits(wantChoose.X) || Float.floatToRawIntBits(choose.Y)!=Float.floatToRawIntBits(wantChoose.Y))) throw new AssertionError("choose "+i);
                Float leftValue = left==null ? null : left.X, rightValue = right==null ? null : right.X;
                Float f = t.PointerProbeScript.PointerProbe.FloatFirst(leftValue,rightValue), c = t.PointerProbeScript.PointerProbe.FloatChoose(present,leftValue,rightValue);
                Float wantF = leftValue==null ? rightValue : leftValue, wantC = present ? leftValue : rightValue;
                if ((f==null)!=(wantF==null) || (c==null)!=(wantC==null)) throw new AssertionError("scalar null state "+i);
                if (f!=null && Float.floatToRawIntBits(f)!=Float.floatToRawIntBits(wantF)) throw new AssertionError("float first "+i);
                if (c!=null && Float.floatToRawIntBits(c)!=Float.floatToRawIntBits(wantC)) throw new AssertionError("float choose "+i);
                if (first!=null) {
                    first.X=17;
                    if (Float.floatToRawIntBits(wantFirst.X)!=Float.floatToRawIntBits(wantFirst==left ? x:y)) throw new AssertionError("aliased selection "+i);
                }
                float optional=t.PointerProbeScript.PointerProbe.Optional(x,y,present), optionalExpected=present?x+x:y+0f;
                if (Float.floatToRawIntBits(optional)!=Float.floatToRawIntBits(optionalExpected) && !(Float.isNaN(optional)&&Float.isNaN(optionalExpected))) throw new AssertionError("optional "+i);
                float lift=t.PointerProbeScript.PointerProbe.Lift(x,y,present), liftExpected=present?x:0f;
                float lift3=t.PointerProbeScript.PointerProbe.Lift3(x,y,present);
                if (Float.floatToRawIntBits(lift3)!=Float.floatToRawIntBits(liftExpected) && !(Float.isNaN(lift3)&&Float.isNaN(liftExpected))) throw new AssertionError("lift3 "+i);
                if (Float.floatToRawIntBits(lift)!=Float.floatToRawIntBits(liftExpected) && !(Float.isNaN(lift)&&Float.isNaN(liftExpected))) throw new AssertionError("lift "+i);
                if (Float.floatToRawIntBits(replacement)!=Float.floatToRawIntBits(replacementExpected) && !(Float.isNaN(replacement)&&Float.isNaN(replacementExpected))) throw new AssertionError("replacement "+i);
                if (Float.floatToRawIntBits(actual)!=Float.floatToRawIntBits(expected) && !(Float.isNaN(actual)&&Float.isNaN(expected))) throw new AssertionError(i);
            }
            return "65536";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result.trim(), "65536");
}

#[allow(
    clippy::new_without_default,
    clippy::needless_return,
    clippy::unused_unit,
    dead_code
)]
mod generated_collections {
    include!("fixtures/native_vector_collections.g.rs");
}

#[test]
fn exact_vectors_in_owned_array_and_list() {
    let source = r#"
using System.Numerics;
using System.Collections.Generic;
public sealed class Graph {
    private Vector2[] _points = new Vector2[256];
    private List<Vector3> _history = new List<Vector3>();
    public void Set(i32 index, Vector2 value) { _points[index] = value; }
    public readonly Vector2 Read(i32 index) => _points[index];
    public void Add(Vector3 value) { _history.Add(value); }
    public readonly Vector3 ReadHistory(i32 index) => _history[index];
    public void ReplaceHistory(i32 index, Vector3 value) { _history[index] = value; }
}
"#;
    let generated = lower("Graph.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.requires_sdk());
    if std::env::var_os("YOG_UPDATE_VECTOR_FIXTURE").is_some() {
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/native_vector_collections.g.rs"
            ),
            format!("{}\n", generated.code.trim_end()),
        )
        .unwrap();
    } else {
        assert_eq!(
            generated.code.trim_end(),
            include_str!("fixtures/native_vector_collections.g.rs").trim_end()
        );
    }
    use generated_collections::YsGraph;
    use yog_api::graphics::{Vec2, Vec3};
    let mut graph = YsGraph::new();
    assert_eq!(graph.ys_Read(255), Vec2::default());
    graph.ys_Add(Vec3::default());
    let mut random = 0x857291ab12u64;
    let mut next = || {
        random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
        f32::from_bits(random as u32)
    };
    for i in 0..65536 {
        let (x, y, z) = (next(), next(), next());
        let index = i % 256;
        graph.ys_Set(index, Vec2::new(x, y));
        graph.ys_ReplaceHistory(0, Vec3::new(z, x, y));
        let point = graph.ys_Read(index);
        let history = graph.ys_ReadHistory(0);
        assert_eq!(
            [
                point.x.to_bits(),
                point.y.to_bits(),
                history.x.to_bits(),
                history.y.to_bits(),
                history.z.to_bits()
            ],
            [
                x.to_bits(),
                y.to_bits(),
                z.to_bits(),
                x.to_bits(),
                y.to_bits()
            ]
        );
    }
    let Some(result) = support::run(
        &[("Graph.ys", source)],
        r#"
        ((java.util.function.Supplier<String>)() -> {
            var graph = new t.GraphScript.Graph();
            var zero = graph.Read(255);
            if(zero == null || Float.floatToRawIntBits(zero.X)!=0 || Float.floatToRawIntBits(zero.Y)!=0) throw new AssertionError("default vector");
            zero.X=17f;
            if(graph.Read(255).X!=0f || graph.Read(254).X!=0f) throw new AssertionError("aliased default vector");
            var stored = new dev.yog.script.numerics.Vector2(-0f, Float.NaN);
            graph.Set(0, stored);
            stored.Y=42f;
            if(Float.floatToRawIntBits(graph.Read(0).X)!=0x80000000 || !Float.isNaN(graph.Read(0).Y)) throw new AssertionError("aliased input or lost signed zero");
            graph.Add(new dev.yog.script.numerics.Vector3(0f,0f,0f));
            long random = 0x857291ab12L;
            for(int i=0;i<65536;i++) {
                random=random*6364136223846793005L+1; float x=Float.intBitsToFloat((int)random);
                random=random*6364136223846793005L+1; float y=Float.intBitsToFloat((int)random);
                random=random*6364136223846793005L+1; float z=Float.intBitsToFloat((int)random);
                graph.Set(i%256,new dev.yog.script.numerics.Vector2(x,y));
                graph.ReplaceHistory(0,new dev.yog.script.numerics.Vector3(z,x,y));
                var point=graph.Read(i%256); var history=graph.ReadHistory(0);
                if(Float.floatToRawIntBits(point.X)!=Float.floatToRawIntBits(x)||Float.floatToRawIntBits(point.Y)!=Float.floatToRawIntBits(y)||Float.floatToRawIntBits(history.X)!=Float.floatToRawIntBits(z)||Float.floatToRawIntBits(history.Y)!=Float.floatToRawIntBits(x)||Float.floatToRawIntBits(history.Z)!=Float.floatToRawIntBits(y)) throw new AssertionError(i);
            }
            return "65536";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result.trim(), "65536");
}
