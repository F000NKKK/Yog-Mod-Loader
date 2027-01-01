//! Mutable authored value structs copy their scalar state instead of aliasing it.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 4] = [
    (
        "Point.ys",
        "public struct Point(i32 x, i32 y) { public i32 X = x; public i32 Y = y; }",
    ),
    (
        "Geometry.ys",
        r#"
mod Geometry {
    public static Point Offset(Point point, i32 dx) {
        let mut moved = point;
        moved.X += dx;
        return moved;
    }
    public static i32 Read(in Point point) => point.X;
    public static i32 OriginalX(i32 x, i32 y, i32 dx) {
        let original = new Point(x, y);
        let moved = Offset(original, dx);
        let mut copy = original;
        let before = Read(in copy);
        copy = moved;
        return Read(in copy) - before;
    }
}
"#,
    ),
    (
        "Payload.ys",
        r#"
public struct Payload(i8 a, i16 b, i32 c, i64 d, u8 e, u16 f, u32 g, u64 h, f32 i, f64 j, bool k) {
    public i8 A = a;
    public i16 B = b;
    public i32 C = c;
    public i64 D = d;
    public u8 E = e;
    public u16 F = f;
    public u32 G = g;
    public u64 H = h;
    public f32 I = i;
    public f64 J = j;
    public bool K = k;
}
"#,
    ),
    (
        "ValueOperations.ys",
        r#"
mod ValueOperations {
    public static Payload Invert(in Payload payload) {
        let mut result = payload;
        result.K = !result.K;
        return result;
    }
}
"#,
    ),
];

#[test]
fn scalar_structs_copy_and_mutate_without_identity() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let work = std::env::temp_dir().join(format!("yog-native-value-struct-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let source = YsPayload::new(i8::MIN, i16::MIN, i32::MIN, i64::MIN, u8::MAX, u16::MAX, u32::MAX, u64::MAX,
        f32::from_bits(0xffc00002), f64::from_bits(0x8000000000000000), true);
    let value = ys_Invert(&source);
    assert_eq!((value.f_A, value.f_B, value.f_C, value.f_D), (i8::MIN, i16::MIN, i32::MIN, i64::MIN));
    assert_eq!((value.f_E, value.f_F, value.f_G, value.f_H), (u8::MAX, u16::MAX, u32::MAX, u64::MAX));
    assert_eq!(value.f_I.to_bits(), 0xffc00002);
    assert_eq!(value.f_J.to_bits(), 0x8000000000000000);
    assert!(!value.f_K && source.f_K);
    for i in 0..65536i32 {{
        let x = i32::MAX.wrapping_sub(i);
        let p = YsPoint::new(x, -i);
        let q = ys_Offset(p, 65536);
        assert_eq!(q.f_X, x.wrapping_add(65536));
        assert_eq!(q.f_Y, -i);
        assert_eq!(p.f_X, x);
        assert_eq!(ys_OriginalX(x, -i, 65536), 65536);
    }}
}}
"#
        ),
    )
    .unwrap();
    let executable = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(&executable).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn scalar_struct_copy_matches_real_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var source = new t.PayloadScript.Payload(Byte.MIN_VALUE, Short.MIN_VALUE, Integer.MIN_VALUE, Long.MIN_VALUE, 255, 65535, 4294967295L, -1L,
                Float.intBitsToFloat(0xffc00002), Double.longBitsToDouble(0x8000000000000000L), true);
            var value = t.ValueOperationsScript.ValueOperations.Invert(source);
            if(value.A!=Byte.MIN_VALUE || value.B!=Short.MIN_VALUE || value.C!=Integer.MIN_VALUE || value.D!=Long.MIN_VALUE) return "signed";
            if(value.E!=255 || value.F!=65535 || value.G!=4294967295L || value.H!=-1L) return "unsigned";
            if(Float.floatToRawIntBits(value.I)!=0xffc00002 || Double.doubleToRawLongBits(value.J)!=0x8000000000000000L || value.K || !source.K) return "copy";
            for(int i=0;i<65536;i++) {
                int x = Integer.MAX_VALUE-i;
                if(t.GeometryScript.Geometry.OriginalX(x,-i,65536)!=65536) return "mismatch";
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
fn unsupported_storage_and_writes_are_refused() {
    for source in [
        "public struct Bad(string x) { public string X = x; }",
        "public struct Bad(i32 x) { public i32 X = x; public i32 Y = X; }",
        "public struct Bad(i32 x) { public i32 X = x; public i32 Read<T>(T value) => X; }",
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Bad.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
    for source in [
        "mod Bad { public static i32 Change(in Point p) { p.X = 1; return p.X; } }",
        "mod Bad { public static i32 Change(Point p) { let copy = p; copy.X = 1; return copy.X; } }",
        "mod Bad { [Provide(\"test:bad\")] public static i32 Read(Point point) => point.X; }",
        "mod Bad { [Provide(\"test:bad\")] public static Point Read(i32 x) => new Point(x, 0); }",
        "mod Bad { public static bool Equal(Point a, Point b) => a == b; }",
        "mod Bad { public static Point Read(Point[] points) => points[0]; }",
        "mod Bad { public static Point Read(List<Point> points) => points[0]; }",
        "public struct Bad(Point? p) { public Point? P = p; }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Point.ys",
                    text: SOURCES[0].1
                },
                NativeSource {
                    name: "Bad.ys",
                    text: source
                }
            ])
            .is_err(),
            "{source}"
        );
    }
}
