//! Native methods work on the checked value carrier instead of a separate class.
#[allow(dead_code)] // This fixture intentionally uses the warning-aware helper.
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
    public void Offset(i32 dx, i32 dy) {
        X += dx;
        this.Y += dy;
    }
    public readonly i32 Sum() { return X + this.Y; }
    public readonly i32 Echo(i32 X) {
        let Y = X + 4;
        return Y + this.X;
    }
}
"#,
    ),
    (
        "Frame.ys",
        r#"
public struct Frame(Point p) {
    public Point Pos = p;
    public void Shift(i32 delta) {
        this.Pos.Offset(delta, 7);
    }
    public void Reset(i32 value) {
        Pos = new Point(value, value);
    }
    public readonly i32 Read() => Pos.Sum();
}
"#,
    ),
    (
        "Example.ys",
        r#"
mod Example {
    private static void Advance(ref Frame value, i32 n) { value.Shift(n); }
    public static i32 Run(i32 seed) {
        let original = new Frame(new Point(seed, 3));
        let mut copy = original;
        Advance(ref copy, 17);
        let before = copy.Read() - original.Read();
        copy.Reset(seed);
        return copy.Read() - original.Read() + before + copy.Pos.Echo(2) - seed - 6;
    }
}
"#,
    ),
];

#[test]
fn mutable_struct_methods_update_the_original_place() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(
        code.contains("fn ys_Offset(&mut self") && code.contains("fn ys_Sum(&self"),
        "{code}"
    );
    assert!(
        !code.contains("Box<") && !code.contains(".clone()"),
        "{code}"
    );
    let work = std::env::temp_dir().join(format!(
        "yog-native-mutable-struct-methods-{}",
        std::process::id()
    ));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(std::mem::size_of::<YsFrame>(), 8);
    for i in 0..65536i32 {{
        assert_eq!(ys_Run(i32::MAX.wrapping_sub(i)), i32::MAX.wrapping_sub(i).wrapping_add(21));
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
fn mutable_struct_methods_match_real_jvm() {
    let Some(result) = support::run_warned(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                int seed = Integer.MAX_VALUE-i;
                if(t.ExampleScript.Example.Run(seed)!=seed+21) return "mismatch";
            }
            return "PASS";
        }).get()
    "#,
        &["YS0013"], // Intentional field shadowing with non-camelCase local names.
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn mutating_value_calls_require_the_original_exclusive_place() {
    for source in [
        "mod Bad { public static void Change(in Point p) { p.Offset(1, 2); } }",
        "mod Bad { public static void Change() { let p = new Point(1, 2); p.Offset(3, 4); } }",
        "public struct Bad(Point p) { public Point Pos = p; public readonly void Change() { Pos.Offset(1, 2); } }",
        "public struct Bad(Point p) { public Point Pos = p; public readonly void Change() { this.Pos.X = 7; } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: SOURCES[0].0,
                    text: SOURCES[0].1
                },
                NativeSource {
                    name: "Bad.ys",
                    text: source
                },
            ])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn private_value_fields_are_inline_and_preserve_encapsulation() {
    let sources = [
        (
            "Counter.ys",
            r#"public struct Counter(i32 initial) {
    private i32 _value = initial;
    private readonly i32 _step = 3;
    public void Advance() { _value += _step; }
    public readonly i32 Read() => _value;
    public readonly i32 Difference(in Counter other) => _value - other._value;
}"#,
        ),
        (
            "Example.ys",
            r#"mod Example {
    public static i32 Run(i32 seed) {
        let original = new Counter(seed);
        let mut copy = original;
        copy.Advance();
        return copy.Difference(in original) + original.Read() - seed;
    }
}"#,
        ),
    ];
    let code = lower_project(&sources.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(!code.contains("pub f__value:"));
    assert!(!code.contains("pub f__step:"));
    let work = std::env::temp_dir().join(format!(
        "yog-native-private-value-fields-{}",
        std::process::id()
    ));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(std::mem::size_of::<YsCounter>(), 8);
    for seed in 0..65536i32 {{
        assert_eq!(ys_Run(i32::MAX.wrapping_sub(seed)), 3);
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
    let Some(result) = support::run(
        &sources,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                if(t.ExampleScript.Example.Run(Integer.MAX_VALUE-i)!=3) return "mismatch";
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
fn readonly_nested_value_fields_cannot_open_mutable_loans() {
    let point = NativeSource {
        name: SOURCES[0].0,
        text: SOURCES[0].1,
    };
    for source in [
        "public struct Bad(Point p) { private readonly Point _point = p; public void Change() { _point.Offset(1, 2); } }",
        "public struct Bad(Point p) { public readonly Point Pos = p; public void Change() { this.Pos.X = 7; } }",
    ] {
        assert!(
            lower_project(&[
                point,
                NativeSource {
                    name: "Bad.ys",
                    text: source
                }
            ])
            .is_err(),
            "{source}"
        );
    }
    let fixed = NativeSource {
        name: "Fixed.ys",
        text: "public struct Fixed(Point p) { public readonly Point Pos = p; }",
    };
    let outside = NativeSource {
        name: "Outside.ys",
        text: "mod Outside { public static void Run() { let mut value = new Fixed(new Point(1, 2)); value.Pos.Offset(3, 4); } }",
    };
    assert!(lower_project(&[point, fixed, outside]).is_err());
}
