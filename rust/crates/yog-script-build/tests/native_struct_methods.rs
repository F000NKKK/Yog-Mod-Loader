//! Native methods work on the checked value carrier instead of a separate class.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 2] = [
    (
        "Point.ys",
        r#"
public struct Point(i32 x, i32 y) {
    public i32 X = x;
    public i32 Y = y;
    public readonly i32 Sum() => X + this.Y;
    public readonly i32 Twice() => Sum() + this.Sum();
    public readonly Point Shift(i32 delta) => new Point(X + delta, Y);
    public static Point Add(Point a, Point b) => new Point(a.X + b.X, a.Y + b.Y);
    public readonly Point Double() => Add(this, this);
}
"#,
    ),
    (
        "Example.ys",
        r#"
mod Example {
    public static i32 Run(i32 seed) {
        let p = new Point(seed, 7);
        let q = p.Shift(17).Double();
        let same = Point.Add(p, p);
        return q.Twice() - same.Sum();
    }
}
"#,
    ),
];

#[test]
fn readonly_struct_methods_use_inline_values() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let work =
        std::env::temp_dir().join(format!("yog-native-struct-methods-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(&input, format!(r#"{code}
fn main() {{
    for i in 0..65536i32 {{
        assert_eq!(ys_Run(i32::MAX.wrapping_sub(i)), i32::MAX.wrapping_sub(i).wrapping_mul(2).wrapping_add(82));
    }}
}}"#)).unwrap();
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
fn readonly_struct_methods_match_real_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                int seed = Integer.MAX_VALUE-i;
                if(t.ExampleScript.Example.Run(seed)!=2*seed+82) return "mismatch";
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
fn unsupported_value_methods_do_not_silently_change_semantics() {
    for source in [
        "public struct Bad(i32 x) { public i32 X = x; public readonly string Name() => \"bad\"; }",
        "public struct Bad(i32 x) { public i32 X = x; public readonly i32 Read() { X += 1; return X; } }",
        "public struct Bad(i32 x) { public i32 X = x; public readonly i32 Read() => X; public readonly i32 Read(i32 n) => X + n; }",
        "public struct Bad(i32 x) { public i32 X = x; public static i32 Read() => X; }",
        "public struct Bad(i32 x) { public i32 X = x; public i32 Change<T>(T value) { X += 1; return X; } }",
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
}
