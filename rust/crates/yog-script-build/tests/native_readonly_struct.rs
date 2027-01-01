//! Whole-structure readonly semantics must survive both native and JVM lowering.
#[allow(dead_code)] // Only the ordinary JVM fixture is needed here.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const FROZEN: &str = r#"
public readonly struct Frozen(i32 x, i32 y) {
    public i32 X = x;
    private i32 _y = y;
    public i32 Sum() => X + _y;
    public Frozen Offset(i32 dx) => new Frozen(X + dx, _y);
}
"#;

const EXAMPLE: &str = r#"
mod Example {
    public static i32 Run(i32 seed) {
        let p = new Frozen(seed, 3);
        let q = p.Offset(17);
        return q.Sum() - p.Sum() + q.X - p.X;
    }
}
"#;

#[test]
fn readonly_struct_has_inline_immutable_storage_and_methods() {
    let code = lower_project(&[
        NativeSource {
            name: "Frozen.ys",
            text: FROZEN,
        },
        NativeSource {
            name: "Example.ys",
            text: EXAMPLE,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(
        code.contains("fn ys_Sum(&self") && code.contains("fn ys_Offset(&self"),
        "{code}"
    );
    assert!(
        !code.contains("pub f_X:") && !code.contains("pub f__y:"),
        "{code}"
    );
    let work =
        std::env::temp_dir().join(format!("yog-native-readonly-struct-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"
mod generated {{ {code} }}
fn main() {{
    assert_eq!(std::mem::size_of::<generated::YsFrozen>(), 8);
    assert_eq!(generated::YsFrozen::new(4, 5).ys_X(), 4);
    for seed in 0..65536i32 {{
        assert_eq!(generated::ys_Run(i32::MAX.wrapping_sub(seed)), 34);
    }}
}}
"#
        ),
    )
    .unwrap();
    let output = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&output).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
    let Some(result) = support::run(
        &[("Frozen.ys", FROZEN), ("Example.ys", EXAMPLE)],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                if(t.ExampleScript.Example.Run(Integer.MAX_VALUE-i)!=34) return "mismatch";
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
fn readonly_storage_cannot_be_written_or_mutably_lent() {
    for source in [
        "mod Bad { public static void Change() { let mut p = new Frozen(1, 2); p.X = 3; } }",
        "mod Bad { private static void Advance(ref i32 x) { x += 1; } public static void Change() { let mut p = new Frozen(1, 2); Advance(ref p.X); } }",
        "public readonly struct Bad(i32 x) { public i32 X = x; public void Change() { X += 1; } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Frozen.ys",
                    text: FROZEN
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
