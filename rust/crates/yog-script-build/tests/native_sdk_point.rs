//! The world SDK's fractional Point stays binary64 across native classes.
mod support;
use std::{fs, path::Path, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 4] = [
    (
        "Delivery.ys",
        r#"public sealed class Delivery {
        private readonly f64 _height;
        public Delivery(f64 height) { _height = height; }
        public readonly Point Offset(BlockPos origin, Point viewer) {
            return new Point(viewer.X - (f64)origin.X, viewer.Y - ((f64)origin.Y + _height), viewer.Z - (f64)origin.Z);
        }
        public readonly f64 DistanceSquared(BlockPos origin, Point viewer) {
            let difference = Offset(origin, viewer);
            return difference.X*difference.X + difference.Y*difference.Y + difference.Z*difference.Z;
        }
        public readonly Point Identity(Point viewer) => viewer;
        public readonly BlockPos Block(BlockPos origin) => origin;
        public readonly bool SameBlock(BlockPos a, BlockPos b) => a == b;
        public readonly bool DifferentBlock(BlockPos a, BlockPos b) => a != b;
    }"#,
    ),
    (
        "StoredLocation.ys",
        r#"public sealed class StoredLocation {
        private readonly BlockPos _origin;
        private readonly Point _point;
        private readonly BlockPos _zero = new BlockPos(0, 0, 0);
        private BlockPos _current;
        private Point _cursor;
        public StoredLocation(BlockPos origin, Point point) { _origin = origin; _point = point; _current = origin; _cursor = point; }
        public readonly BlockPos Origin() => _origin;
        public readonly BlockPos Current() => _current;
        public void SetCurrent(BlockPos value) { _current = value; }
        public readonly Point Cursor() => _cursor;
        public void SetCursor(Point value) { _cursor = value; }
        public readonly Point Viewer() => _point;
        public readonly i32 X() => _origin.X;
        public readonly bool IsZero() => _origin == _zero;
        public readonly f64 Z() => _point.Z;
        public readonly Point Map(Func<BlockPos, Point> map) => map(_origin);
    }"#,
    ),
    (
        "Sample.ys",
        "public record Sample(Point Viewer, u64 Sequence);",
    ),
    (
        "Probe.ys",
        r#"mod Probe {
        public static Point Identity(Sample sample) => sample.Viewer;
        public static f64 X(Point viewer) => viewer.X;
        public static f64 Y(Point viewer) => viewer.Y;
        public static f64 Z(Point viewer) => viewer.Z;
        public static BlockPos Resolve(Point viewer, Func<Point, BlockPos> lookup) => lookup(viewer);
        public static Point Read(Func<Point> read) => read.Invoke();
        public static Point ReplacePoint(Point original, Point replacement, bool replace) {
            let mut value = original;
            if (replace) { value = replacement; }
            return value;
        }
        public static BlockPos ReplaceBlock(BlockPos original, BlockPos replacement, bool replace) {
            let mut value: BlockPos = original;
            if (replace) { value = replacement; }
            return value;
        }
        public static Point Rotate(Point original) {
            let mut value = original;
            for (let mut i = 0; i < 2; i += 1) {
                value = new Point(value.Z, value.X, value.Y);
            }
            return value;
        }
    }"#,
    ),
];

#[test]
fn canonical_point_is_a_value_not_a_wrapper() {
    let project = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(project.requires_sdk());
    let code = project.code;
    for expected in [
        "v_origin: ::yog_api::BlockPos",
        "v_viewer: ::yog_api::Point",
        "-> ::yog_api::Point",
        "f_Viewer: ::yog_api::Point",
        "f__origin: ::yog_api::BlockPos",
        "f__point: ::yog_api::Point",
        "f__zero: ::yog_api::BlockPos",
        "f__current: ::yog_api::BlockPos",
        "f__cursor: ::yog_api::Point",
        "FnMut(::yog_api::BlockPos) -> ::yog_api::Point",
        "FnMut(::yog_api::Point) -> ::yog_api::BlockPos",
        "FnMut() -> ::yog_api::Point",
    ] {
        assert!(code.contains(expected), "{code}");
    }
    for forbidden in [
        "Box<",
        ".clone()",
        "impl Eq for YsSample",
        "impl PartialEq for YsSample",
        "impl ::std::hash::Hash for YsSample",
    ] {
        assert!(!code.contains(forbidden), "{code}");
    }
    let root = std::env::temp_dir().join(format!("yog-sdk-point-{}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    fs::write(root.join("Cargo.toml"), format!("[package]\nname='sdk-point-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\n", api.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        root.join("Cargo.lock"),
    )
    .unwrap();
    fs::write(root.join("src/main.rs"),format!(r#"{code}
fn main() {{
    let service = YsDelivery::new(0.5);
    let same = |a:f64,b:f64| assert!(a.to_bits()==b.to_bits() || a.is_nan() && b.is_nan(), "{{a}} != {{b}}");
    let mut random=0x594f475343617374u64;
    let edge=[0u64,1<<63,1,1u64<<52,0x7fefffffffffffff,0x7ff0000000000000,0xfff0000000000000,0x7ff800000000003a];
    for i in 0..65536i32 {{
        random=random.wrapping_mul(6364136223846793005).wrapping_add(1);
        let bits=edge.get(i as usize).copied().unwrap_or(random);
        let point=::yog_api::Point {{x:f64::from_bits(bits), y:f64::from_bits(bits.rotate_left(21)), z:f64::from_bits(bits.rotate_left(42))}};
        let pos=::yog_api::BlockPos::new(i32::MAX-i,i32::MIN+i,-i);
        let mut stored=YsStoredLocation::new(pos,point);
        assert_eq!(stored.ys_Origin(),pos);
        assert_eq!(stored.ys_Current(),pos);
        let moved=::yog_api::BlockPos::new(pos.z,pos.x,pos.y);
        stored.ys_SetCurrent(moved);
        assert_eq!(stored.ys_Current(),moved);
        assert_eq!(stored.ys_Cursor().x.to_bits(),point.x.to_bits());
        let next=::yog_api::Point {{x:point.z,y:point.x,z:point.y}};
        stored.ys_SetCursor(next);
        assert_eq!(stored.ys_Cursor().x.to_bits(),next.x.to_bits());
        assert_eq!(stored.ys_Cursor().y.to_bits(),next.y.to_bits());
        assert_eq!(stored.ys_Cursor().z.to_bits(),next.z.to_bits());
        assert_eq!(stored.ys_Origin(),pos);
        assert_eq!(stored.ys_X(),pos.x);
        assert_eq!(stored.ys_Viewer().x.to_bits(),point.x.to_bits());
        assert_eq!(stored.ys_Z().to_bits(),point.z.to_bits());
        assert!(!stored.ys_IsZero());
        let mut calls=0;
        let mapped=stored.ys_Map(|actual| {{assert_eq!(actual,pos); calls+=1; point}});
        assert_eq!(calls,1);
        assert_eq!(mapped.x.to_bits(),point.x.to_bits());
        assert_eq!(mapped.y.to_bits(),point.y.to_bits());
        assert_eq!(mapped.z.to_bits(),point.z.to_bits());
        let actual=ys_Resolve(point, |input| {{
            assert_eq!(input.x.to_bits(),point.x.to_bits());
            assert_eq!(input.y.to_bits(),point.y.to_bits());
            assert_eq!(input.z.to_bits(),point.z.to_bits());
            pos
        }});
        assert_eq!(actual,pos);
        assert_eq!(ys_Read(|| point).z.to_bits(),point.z.to_bits());
        let replaced=ys_ReplacePoint(point,next,i%2==0);
        let expected=if i%2==0 {{next}} else {{point}};
        assert_eq!(replaced.x.to_bits(),expected.x.to_bits());
        assert_eq!(replaced.y.to_bits(),expected.y.to_bits());
        assert_eq!(replaced.z.to_bits(),expected.z.to_bits());
        assert_eq!(ys_ReplaceBlock(pos,moved,i%2==0), if i%2==0 {{moved}} else {{pos}});
        let rotated=ys_Rotate(point);
        assert_eq!(rotated.x.to_bits(),point.y.to_bits());
        assert_eq!(rotated.y.to_bits(),point.z.to_bits());
        assert_eq!(rotated.z.to_bits(),point.x.to_bits());
        assert!(YsStoredLocation::new(::yog_api::BlockPos::new(0,0,0),point).ys_IsZero());
        let copy=service.ys_Identity(point);
        assert_eq!(copy.x.to_bits(),point.x.to_bits());
        assert_eq!(copy.y.to_bits(),point.y.to_bits());
        assert_eq!(copy.z.to_bits(),point.z.to_bits());
        let sample=YsSample::new(point,u64::MAX-i as u64);
        assert_eq!(ys_Identity(sample).z.to_bits(),point.z.to_bits());
        let offset=service.ys_Offset(pos,point);
        let (x,y,z)=(point.x-f64::from(pos.x),point.y-(f64::from(pos.y)+0.5),point.z-f64::from(pos.z));
        same(offset.x,x); same(offset.y,y); same(offset.z,z);
        same(service.ys_DistanceSquared(pos,point),x*x+y*y+z*z);
        assert_eq!(service.ys_Block(pos),pos);
        let different=::yog_api::BlockPos::new(pos.x,pos.y,pos.z-1);
        assert!(service.ys_SameBlock(pos,::yog_api::BlockPos::new(pos.x,pos.y,pos.z)));
        assert!(!service.ys_DifferentBlock(pos,pos));
        assert!(!service.ys_SameBlock(pos,different));
        assert!(service.ys_DifferentBlock(pos,different));
    }}
}}
"#)).unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("native-event-probe");
    for profile in [&[][..], &["--release"][..]] {
        let result = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(profile)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn point_math_matches_real_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var service = new t.DeliveryScript.Delivery(0.5);
            long random=0x594f475343617374L;
            long[] edge={0L,Long.MIN_VALUE,1L,1L<<52,0x7fefffffffffffffL,0x7ff0000000000000L,0xfff0000000000000L,0x7ff800000000003aL};
            for(int i=0;i<65536;i++) {
                random=random*6364136223846793005L+1L;
                long bits=i<edge.length ? edge[i] : random;
                double x=Double.longBitsToDouble(bits), y=Double.longBitsToDouble(Long.rotateLeft(bits,21)), z=Double.longBitsToDouble(Long.rotateLeft(bits,42));
                var point=new dev.yog.bus.YogTypes.Point(x,y,z);
                var origin=new dev.yog.bus.YogTypes.BlockPos(Integer.MAX_VALUE-i,Integer.MIN_VALUE+i,-i);
                var stored=new t.StoredLocationScript.StoredLocation(origin,point);
                if(!stored.Current().equals(origin)) return "initial field";
                var moved=new dev.yog.bus.YogTypes.BlockPos(-i,Integer.MAX_VALUE-i,Integer.MIN_VALUE+i);
                stored.SetCurrent(moved);
                if(!stored.Current().equals(moved) || !stored.Origin().equals(origin)) return "mutable field";
                if(Double.doubleToRawLongBits(t.ProbeScript.Probe.X(stored.Cursor()))!=Double.doubleToRawLongBits(x)) return "initial cursor";
                stored.SetCursor(new dev.yog.bus.YogTypes.Point(z,x,y));
                var cursor=stored.Cursor();
                if(Double.doubleToRawLongBits(t.ProbeScript.Probe.X(cursor))!=Double.doubleToRawLongBits(z) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Y(cursor))!=Double.doubleToRawLongBits(x) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Z(cursor))!=Double.doubleToRawLongBits(y)) return "mutable cursor";
                if(!stored.Origin().equals(origin) || stored.X()!=Integer.MAX_VALUE-i || stored.IsZero() || Double.doubleToRawLongBits(t.ProbeScript.Probe.X(stored.Viewer()))!=Double.doubleToRawLongBits(x) || Double.doubleToRawLongBits(stored.Z())!=Double.doubleToRawLongBits(z)) return "stored value";
                if(!new t.StoredLocationScript.StoredLocation(new dev.yog.bus.YogTypes.BlockPos(0,0,0),point).IsZero()) return "stored initializer";
                int[] calls={0};
                var mapped=stored.Map(input -> {
                    if(!input.equals(origin)) throw new AssertionError("map input");
                    calls[0]++;
                    return point;
                });
                if(calls[0]!=1 || Double.doubleToRawLongBits(t.ProbeScript.Probe.X(mapped))!=Double.doubleToRawLongBits(x) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Y(mapped))!=Double.doubleToRawLongBits(y) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Z(mapped))!=Double.doubleToRawLongBits(z)) return "map output";
                var resolved=t.ProbeScript.Probe.Resolve(point,input -> {
                    if(Double.doubleToRawLongBits(t.ProbeScript.Probe.X(input))!=Double.doubleToRawLongBits(x) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Y(input))!=Double.doubleToRawLongBits(y) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Z(input))!=Double.doubleToRawLongBits(z)) throw new AssertionError("resolve input");
                    return origin;
                });
                if(!resolved.equals(origin) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Z(t.ProbeScript.Probe.Read(() -> point)))!=Double.doubleToRawLongBits(z)) return "callback result";
                var next=new dev.yog.bus.YogTypes.Point(z,x,y);
                var replaced=t.ProbeScript.Probe.ReplacePoint(point,next,i%2==0);
                if(Double.doubleToRawLongBits(replaced.x())!=Double.doubleToRawLongBits(i%2==0?z:x) || Double.doubleToRawLongBits(replaced.y())!=Double.doubleToRawLongBits(i%2==0?x:y) || Double.doubleToRawLongBits(replaced.z())!=Double.doubleToRawLongBits(i%2==0?y:z)) return "mutable local point";
                if(!t.ProbeScript.Probe.ReplaceBlock(origin,moved,i%2==0).equals(i%2==0?moved:origin)) return "mutable local block";
                var rotated=t.ProbeScript.Probe.Rotate(point);
                if(Double.doubleToRawLongBits(rotated.x())!=Double.doubleToRawLongBits(y) || Double.doubleToRawLongBits(rotated.y())!=Double.doubleToRawLongBits(z) || Double.doubleToRawLongBits(rotated.z())!=Double.doubleToRawLongBits(x)) return "mutable local point loop";
                var copy=service.Identity(point);
                if(Double.doubleToRawLongBits(t.ProbeScript.Probe.X(copy))!=Double.doubleToRawLongBits(x) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Y(copy))!=Double.doubleToRawLongBits(y) || Double.doubleToRawLongBits(t.ProbeScript.Probe.Z(copy))!=Double.doubleToRawLongBits(z)) return "identity";
                var sample=new t.SampleScript.Sample(point,-1L-i);
                if(Double.doubleToRawLongBits(t.ProbeScript.Probe.Z(t.ProbeScript.Probe.Identity(sample)))!=Double.doubleToRawLongBits(z)) return "record";
                double dx=x-(Integer.MAX_VALUE-i),dy=y-((double)(Integer.MIN_VALUE+i)+0.5),dz=z-(-i);
                var offset=service.Offset(origin,point);
                if(Double.doubleToLongBits(t.ProbeScript.Probe.X(offset))!=Double.doubleToLongBits(dx) || Double.doubleToLongBits(t.ProbeScript.Probe.Y(offset))!=Double.doubleToLongBits(dy) || Double.doubleToLongBits(t.ProbeScript.Probe.Z(offset))!=Double.doubleToLongBits(dz)) return "offset";
                if(Double.doubleToLongBits(service.DistanceSquared(origin,point))!=Double.doubleToLongBits(dx*dx+dy*dy+dz*dz)) return "distance";
                if(!service.Block(origin).equals(origin)) return "block";
                var equalOrigin=new dev.yog.bus.YogTypes.BlockPos(Integer.MAX_VALUE-i,Integer.MIN_VALUE+i,-i);
                var differentOrigin=new dev.yog.bus.YogTypes.BlockPos(Integer.MAX_VALUE-i,Integer.MIN_VALUE+i,-i-1);
                if(!service.SameBlock(origin,equalOrigin) || service.DifferentBlock(origin,equalOrigin) || service.SameBlock(origin,differentOrigin) || !service.DifferentBlock(origin,differentOrigin)) return "block equality";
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
fn callback_result_alone_links_the_sdk_carrier() {
    let source = "mod Probe { public static f64 Read(Func<Point> read) => read().X; }";
    let result =
        yog_script_build::native::lower("Probe.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(result.requires_sdk());
    assert!(result.code.contains("FnMut() -> ::yog_api::Point"));
    assert!(!result.code.contains("Box<"));
    for text in [
        "mod Bad { static Point? Read(Func<Point?> read) => read(); }",
        "mod Bad { static Point[] Read(Func<Point[]> read) => read(); }",
    ] {
        assert!(
            yog_script_build::native::lower("Bad.ys", text).is_err(),
            "{text}"
        );
    }
}

#[test]
fn point_does_not_invent_new_wire_or_equality_contracts() {
    for text in [
        r#"mod Bad { [Provide("m:bad")] static Point Make(f64 x) => new Point(x, 0.0, 0.0); }"#,
        "mod Bad { static bool Same(Sample a, Sample b) => a == b; }",
        "mod Bad { static bool Same(Point a, Point b) => a == b; }",
        "public sealed class Bad { public Point Change(ref Point value) => value; }",
        "public sealed class Bad { private readonly Point _point; public Bad(ref Point point) { _point = point; } }",
        "public sealed class Bad { public Point _point; public Bad(Point point) { _point = point; } }",
        "public sealed class Bad { private readonly Point _point; public Bad(Point point) { _point = point; } public void Change(Point value) { _point = value; } }",
        "public sealed class Bad { private Point _point; public Bad(Point point) { _point = point; } public readonly void Change(Point value) { _point = value; } }",
        "public sealed class Bad { private Point _point; public Bad(Point point) { _point = point; } public void Change(f64 value) { _point.X = value; } }",
        "mod Bad { static Point Change(Point original, Point next) { let value = original; value = next; return value; } }",
        "mod Bad { static Point Change(Point original) { let mut value = original; value.X = 1.0; return value; } }",
        "mod Bad { static BlockPos Change(in BlockPos original, BlockPos next) { original = next; return original; } }",
        "public sealed class Bad { Dictionary<Sample, i32> Values = new Dictionary<Sample, i32>(); public void Add(Sample sample) { Values.Add(sample, 1); } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Sample.ys",
                    text: SOURCES[2].1
                },
                NativeSource {
                    name: "Bad.ys",
                    text
                }
            ])
            .is_err(),
            "{text}"
        );
    }
    let sources = [
        NativeSource {
            name: "Point.ys",
            text: "public record Point(i32 X);",
        },
        NativeSource {
            name: "Sample.ys",
            text: "public record Sample(Point Viewer);",
        },
    ];
    if let Ok(result) = lower_project(&sources) {
        assert!(!result.requires_sdk());
        assert!(result.code.contains("f_Viewer: YsPoint"));
        assert!(!result.code.contains("::yog_api::Point"));
    }
}
