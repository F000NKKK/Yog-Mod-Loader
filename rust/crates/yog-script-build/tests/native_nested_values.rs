//! Native nested value storage follows the same copy rule as JVM structs.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 4] = [
    (
        "Outer.ys",
        "public struct Outer(Frame frame) { public Frame Value = frame; }",
    ),
    (
        "Frame.ys",
        "public struct Frame(Point pos, i32 serial) { public Point Pos = new Point(pos.X, pos.Y); public i32 Serial = serial; }",
    ),
    (
        "Point.ys",
        "public struct Point(i32 x, i32 y) { public i32 X = x; public i32 Y = y; }",
    ),
    (
        "Example.ys",
        r#"
mod Example {
    public static i32 Read(in Outer value) => value.Value.Pos.X;
    public static i32 Run(i32 x, i32 y, i32 dx) {
        let first = new Outer(new Frame(new Point(x, y), 2));
        let mut second = first;
        second.Value.Pos.X += dx;
        let delta = Read(in second) - Read(in first);
        second.Value.Pos = new Point(3, 5);
        return delta + second.Value.Pos.X + first.Value.Pos.Y + second.Value.Serial;
    }
}
"#,
    ),
];

#[test]
fn nested_values_are_owned_without_allocations() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let work =
        std::env::temp_dir().join(format!("yog-native-nested-values-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(std::mem::size_of::<YsOuter>(), 3 * std::mem::size_of::<i32>());
    for i in 0..65536i32 {{
        assert_eq!(ys_Run(i32::MAX.wrapping_sub(i), -i, 65536), 65541-i);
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
fn nested_values_match_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                if(t.ExampleScript.Example.Run(Integer.MAX_VALUE-i,-i,65536)!=65541-i) return "mismatch";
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
fn nested_storage_requires_acyclic_layout_and_mutable_root() {
    for text in [
        "mod Bad { public static i32 Change(in Outer value) { value.Value.Pos.X = 1; return 0; } }",
        "mod Bad { public static i32 Change(Outer value) { let copy = value; copy.Value.Pos.X = 1; return 0; } }",
        "public struct Bad(Outer? value) { public Outer? Value = value; }",
        "public struct Bad(Bad value) { public Bad Value = value; }",
        "public struct Bad(List<Outer> value) { public List<Outer> Value = value; }",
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
