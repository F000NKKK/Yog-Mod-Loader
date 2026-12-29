//! Immutable record arguments and results are ordinary Copy values through
//! stateless modules, not service frames or heap-backed adapter objects.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 4] = [
    ("Point.ys", "public record Point(i32 X, i32 Y, i32 Z);"),
    (
        "Window.ys",
        "public record Window(Point Origin, u8 Width, u64 Sequence);",
    ),
    (
        "Geometry.ys",
        r#"
mod Geometry {
    public static Point Offset(Point point, i32 dx) => new Point(point.X + dx, point.Y, point.Z);
    public static Window Move(Window window, i32 dx) {
        let origin = Offset(window.Origin, dx);
        return new Window(origin, window.Width, window.Sequence);
    }
}
"#,
    ),
    (
        "Client.ys",
        r#"
mod Client {
    public static Window Advance(Window window, i32 dx) => Geometry.Move(window, dx);
    public static i32 OriginalX(Window window, i32 dx) {
        let moved = Advance(window, dx);
        return moved.Origin.X - window.Origin.X;
    }
}
"#,
    ),
];

#[test]
fn native_stateless_record_functions_use_the_generated_copy_carrier() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("v_window: YsWindow"));
    assert!(code.contains("-> YsWindow"));
    assert!(code.contains("v_point: YsPoint"));
    assert!(!code.contains("Box<") && !code.contains(".clone()"));
    let directory = std::env::temp_dir().join(format!(
        "yog-native-stateless-records-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    for i in 0..65536i32 {{
        let x = i32::MAX.wrapping_sub(i);
        let window = YsWindow::new(YsPoint::new(x, i32::MIN, -i), i as u8, u64::MAX - i as u64);
        let moved = ys_Advance(window, 65536);
        assert_eq!(moved.ys_Origin().ys_X(), x.wrapping_add(65536));
        assert_eq!(moved.ys_Origin().ys_Y(), i32::MIN);
        assert_eq!(moved.ys_Origin().ys_Z(), -i);
        assert_eq!(moved.ys_Width(), i as u8);
        assert_eq!(moved.ys_Sequence(), u64::MAX - i as u64);
        assert_eq!(window.ys_Origin().ys_X(), x);
        assert_eq!(ys_OriginalX(window,65536),65536);
    }}
}}
"#
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&executable).status().unwrap().success());
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn stateless_record_functions_match_real_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                int x=Integer.MAX_VALUE-i;
                var window=new t.WindowScript.Window(new t.PointScript.Point(x,Integer.MIN_VALUE,-i),(byte)i,-1L-i);
                var moved=t.ClientScript.Client.Advance(window,65536);
                if(moved.Origin().X()!=x+65536 || moved.Origin().Y()!=Integer.MIN_VALUE || moved.Origin().Z()!=-i || moved.Width()!=(byte)i || moved.Sequence()!=-1L-i || window.Origin().X()!=x || t.ClientScript.Client.OriginalX(window,65536)!=65536) return "mismatch";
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
fn native_provider_wire_and_reference_classes_are_not_widened_implicitly() {
    for text in [
        "mod Bad { [Provide(\"test:bad\")] public static i32 Read(Window window) => window.Origin.X; }",
        "mod Bad { [Provide(\"test:bad\")] public static Window Read(i32 x) => new Window(new Point(x,0,0),0,(u64)0); }",
    ] {
        let mut files: Vec<_> = SOURCES[..2]
            .iter()
            .map(|(name, text)| NativeSource { name, text })
            .collect();
        files.push(NativeSource {
            name: "Bad.ys",
            text,
        });
        assert!(
            lower_project(&files).is_err(),
            "unexpectedly accepted {text}"
        );
    }
    let files = [
        NativeSource {
            name: "Reference.ys",
            text: "public sealed class Reference { public Reference() {} }",
        },
        NativeSource {
            name: "Bad.ys",
            text: "mod Bad { public static Reference Forward(Reference value) => value; }",
        },
    ];
    assert!(lower_project(&files).is_err());
}
