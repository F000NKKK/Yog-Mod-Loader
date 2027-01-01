//! Method receivers and parameters use the same checked value-loan contract.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Point.ys",
        r#"
public struct Point(i32 x, i32 y) {
    public i32 X = x;
    public i32 Y = y;
    public readonly i32 Distance(in Point p) => X - p.X + Y - p.Y;
    public static void Set(ref Point p, i32 x) { p.X = x; }
    public void Add(in Point p) { X += p.X; Y += p.Y; }
    public readonly void CopyInto(ref Point p) { p = this; }
}
"#,
    ),
    (
        "Frame.ys",
        r#"
public struct Frame(Point p) {
    public Point Pos = p;
    public void Replace(i32 value) { Point.Set(ref Pos, value); }
    public readonly void CopyInto(ref Point target) { Pos.CopyInto(ref target); }
}
"#,
    ),
    (
        "Example.ys",
        r#"
mod Example {
    public static i32 Run(i32 seed) {
        let first = new Point(seed, 7);
        let mut frame = new Frame(first);
        frame.Replace(seed + 11);
        let mut copy = new Point(0, 0);
        frame.CopyInto(ref copy);
        copy.Add(in first);
        return copy.Distance(first) - seed + frame.Pos.Distance(in first);
    }
}
"#,
    ),
];

#[test]
fn method_loans_share_original_storage() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(
        code.contains("v_p: &YsPoint") && code.contains("v_p: &mut YsPoint"),
        "{code}"
    );
    assert!(
        !code.contains("Box<") && !code.contains(".clone()"),
        "{code}"
    );
    let work = std::env::temp_dir().join(format!(
        "yog-native-struct-method-loans-{}",
        std::process::id()
    ));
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
fn method_loans_match_real_jvm() {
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
fn method_loans_reject_overlapping_receivers_and_readonly_places() {
    for source in [
        "mod Bad { public static void Run(Point p) { let mut q = p; q.CopyInto(ref q); } }",
        "mod Bad { public static void Run(Point p) { let mut q = p; q.Add(in q); } }",
        "mod Bad { public static void Run(in Point p) { Point.Set(ref p, 4); } }",
        "public struct Bad(Point p) { public Point Pos = p; public readonly void Run() { Point.Set(ref Pos, 4); } }",
    ] {
        let mut sources = SOURCES
            .map(|(name, text)| NativeSource { name, text })
            .to_vec();
        sources.push(NativeSource {
            name: "Bad.ys",
            text: source,
        });
        assert!(lower_project(&sources).is_err(), "{source}");
    }
}
