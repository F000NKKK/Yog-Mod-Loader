//! The world SDK's fractional Point stays binary64 across native classes.
mod support;
use std::{fs, path::Path, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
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
fn point_does_not_invent_new_wire_or_equality_contracts() {
    for text in [
        r#"mod Bad { [Provide("m:bad")] static Point Make(f64 x) => new Point(x, 0.0, 0.0); }"#,
        "mod Bad { static bool Same(Sample a, Sample b) => a == b; }",
        "mod Bad { static bool Same(Point a, Point b) => a == b; }",
        "public sealed class Bad { public Point Change(ref Point value) => value; }",
        "public sealed class Bad { Dictionary<Sample, i32> Values = new Dictionary<Sample, i32>(); public void Add(Sample sample) { Values.Add(sample, 1); } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Sample.ys",
                    text: SOURCES[1].1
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
