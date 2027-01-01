//! A mutable value loan changes the original place, never a detached copy.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 4] = [
    (
        "Point.ys",
        "public struct Point(i32 x, i32 y) { public i32 X = x; public i32 Y = y; }",
    ),
    (
        "Frame.ys",
        "public struct Frame(Point p) { public Point Pos = p; }",
    ),
    (
        "Geometry.ys",
        r#"
mod Geometry {
    public static void Offset(ref Point p, i32 delta) {
        p.X += delta;
    }
    public static void Replace(ref Point p, i32 x) {
        p = new Point(x, p.Y);
    }
    public static i32 Read(in Point p) => p.X;
}
"#,
    ),
    (
        "Example.ys",
        r#"
mod Example {
    public static void Update(ref Frame frame, i32 delta) {
        let before = Geometry.Read(in frame.Pos);
        Geometry.Offset(ref frame.Pos, delta);
        let after = Geometry.Read(in frame.Pos);
        if (after - before != delta) { frame.Pos.X = 0; }
    }
    public static i32 Run(i32 seed) {
        let first = new Frame(new Point(seed, 7));
        let mut second = first;
        Update(ref second, 17);
        let before = second.Pos.X - first.Pos.X;
        Geometry.Replace(ref second.Pos, 5);
        return before + second.Pos.X + first.Pos.Y;
    }
}
"#,
    ),
];

#[test]
fn nested_ref_struct_mutates_the_original_place() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let work = std::env::temp_dir().join(format!("yog-native-struct-loans-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    for i in 0..65536i32 {{
        assert_eq!(ys_Run(i32::MAX.wrapping_sub(i)), 29);
    }}
}}"#
        ),
    )
    .unwrap();
    let out = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&out).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn nested_ref_struct_matches_actual_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                if(t.ExampleScript.Example.Run(Integer.MAX_VALUE-i)!=29) return "mismatch";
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
fn shared_and_escaping_struct_loans_are_refused() {
    for text in [
        "mod Bad { public static void Set(ref Point p) { p.X = 2; } public static void Run(in Frame f) { Set(ref f.Pos); } }",
        "mod Bad { public static void Set(ref Point p) { p.X = 2; } public static void Run(Point p) { let q = p; Set(ref q); } }",
        "mod Bad { public static void Set(ref Point a, ref Point b) { a = b; } public static void Run(Point p) { let mut q = p; Set(ref q, ref q); } }",
        "mod Bad { [Provide(\"test:bad\")] public static void Set(ref Point p) { p.X = 2; } }",
    ] {
        let mut sources = SOURCES
            .map(|(name, text)| NativeSource { name, text })
            .to_vec();
        sources.push(NativeSource {
            name: "Bad.ys",
            text,
        });
        assert!(lower_project(&sources).is_err(), "{text}");
    }
}
