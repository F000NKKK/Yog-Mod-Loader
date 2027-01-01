//! Author-written synchronous callbacks use a checked lexical loan.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const CONTRACT: &str = "public interface ITransform { readonly i32 Apply(i32 value); }";
const PROVIDER: &str = "public sealed class Transform : ITransform { public readonly i32 Apply(i32 value) => value * 3; }";
const PAINTER: &str = r#"
public sealed class Painter {
    public readonly i32 Visit(i32 value, Func<i32,i32> map) => map(value) + map(value + 1);
    public readonly i32 Run(in ITransform transform, i32 start, i32 offset) {
        return Visit(start, value => transform.Apply(value) + offset);
    }
}
"#;

#[test]
fn native_inline_lambda_keeps_scoped_interface_and_exact_signature() {
    let sources = [
        ("ITransform.ys", CONTRACT),
        ("Transform.ys", PROVIDER),
        ("Painter.ys", PAINTER),
    ];
    let code = lower_project(&sources.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("|v_value: i32|"), "{code}");
    assert!(!code.contains("Box<") && !code.contains("Arc<"), "{code}");
    let dir = std::env::temp_dir().join(format!("yog-inline-callback-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, format!("{code}\nfn main() {{ let p = YsPainter::new(); let t = YsTransform::new(); for x in -256..256 {{ assert_eq!(p.ys_Run(&t, x, 7), x * 6 + 17); }} }}")).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for options in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(options)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
    let expression = r#"new java.util.function.Supplier<Integer>() {
        public Integer get() {
            var p = new t.PainterScript.Painter(); var t0 = new t.TransformScript.Transform();
            for (int x = -256; x < 256; x++) if (p.Run(t0, x, 7) != x * 6 + 17) throw new AssertionError(x);
            return 512;
        }
    }.get()"#;
    if let Some(result) = support::run(&sources, expression) {
        assert_eq!(result, "512");
    }
}

#[test]
fn callbacks_that_can_escape_do_not_get_the_scoped_lowering() {
    let source = r#"public sealed class Leaker {
        public readonly Func<i32,i32> Make(in ITransform t) => value => t.Apply(value);
    }"#;
    assert!(
        lower_project(&[
            NativeSource {
                name: "ITransform.ys",
                text: CONTRACT
            },
            NativeSource {
                name: "Leaker.ys",
                text: source
            }
        ])
        .is_err()
    );
}

#[test]
fn readonly_value_method_accepts_scoped_delegate() {
    let seed = r#"
public readonly struct Seed(i32 value) {
    public i32 Value = value;
    public i32 Visit(Func<i32,i32> map) => map(Value);
}
"#;
    let source = r#"
public sealed class Consumer {
    public readonly i32 Run(in ITransform transform, Seed seed, i32 offset) {
        return seed.Visit(value => transform.Apply(value) + offset);
    }
}
"#;
    let sources = [
        ("ITransform.ys", CONTRACT),
        ("Transform.ys", PROVIDER),
        ("Seed.ys", seed),
        ("Consumer.ys", source),
    ];
    let code = lower_project(&sources.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains(".ys_Visit(|v_value: i32|"), "{code}");
    assert!(!code.contains("Box<"), "{code}");
    let dir =
        std::env::temp_dir().join(format!("yog-inline-value-callback-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, format!("{code}\nfn main() {{ let c = YsConsumer::new(); let t = YsTransform::new(); for x in -256..256 {{ assert_eq!(c.ys_Run(&t, YsSeed::new(x), 7), x * 3 + 7); }} }}")).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for options in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(options)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
    let expression = r#"new java.util.function.Supplier<Integer>() {
        public Integer get() {
            var c = new t.ConsumerScript.Consumer(); var t0 = new t.TransformScript.Transform();
            for (int x = -256; x < 256; x++) if (c.Run(t0, new t.SeedScript.Seed(x), 7) != x * 3 + 7) throw new AssertionError(x);
            return 512;
        }
    }.get()"#;
    if let Some(result) = support::run(&sources, expression) {
        assert_eq!(result, "512");
    }
}
