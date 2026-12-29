//! Shared System.Numerics values are lowered to the native graphics SDK.
mod support;
use yog_script_build::native::lower;

const SOURCE: &str = r#"
using System.Numerics;
public sealed class VectorProbe {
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
    for operation in [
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
    use yog_api::graphics::Vec3;
    for i in 0..values.len() {
        let get = |j| values[(i + j) % values.len()];
        let (ax, ay, az, bx, by, bz) = (get(0), get(7), get(53), get(19), get(3), get(15));
        let a = Vec3::new(ax, ay, az);
        let b = Vec3::new(bx, by, bz);
        same(a.dot(b), ax * bx + ay * by + az * bz);
        same(a.cross(b).x, ay * bz - az * by);
        same(a.cross(b).y, az * bx - ax * bz);
        same(a.cross(b).z, ax * by - ay * bx);
        same(a.length_squared(), ax * ax + ay * ay + az * az);
        same(
            a.length(),
            ((ax * ax + ay * ay + az * az) as f64).sqrt() as f32,
        );
        same((a - b).z, az - bz);
        same((a / bx).y, ay / bx);
        same((a * by).x, ax * by);
        same((-a).z, -az);
        same((a + b).x, ax + bx);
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
        "using System.Numerics; public sealed class Probe { public static Vector3 F() => new Vector3(1.0f32,2.0f32,3.0f32); }",
        "using System.Numerics; public sealed class Probe { public static f32 F(Vector3 v) => v.X; }",
        "using System.Numerics; public sealed class Probe { public static f32 F() { let mut v=new Vector3(1.0f32,2.0f32,3.0f32); v.X=4.0f32; return v.X; } }",
        "using System.Numerics; public sealed class Probe { public static f32 F() { let v=new Vector3(1.0f32,2.0f32,3.0f32); v.X=4.0f32; return v.X; } }",
    ] {
        assert!(lower("Probe.ys", source).is_err(), "{source}");
    }
}
