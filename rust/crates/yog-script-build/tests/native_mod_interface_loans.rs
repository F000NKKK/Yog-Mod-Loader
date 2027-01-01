//! The same checked borrowed interface contracts work in stateless modules and classes.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const CONTRACT: &str = "public interface IRender { readonly i32 Measure(); void Draw(i32 width); }";
const PAINTER: &str = r#"
mod Painter {
    public static void Paint(ref IRender target) {
        target.Draw(target.Measure());
    }
    public static i32 Measure(in IRender target) => target.Measure();
}
"#;
const GRAPH: &str = r#"
mod Graph {
    public static void Render(ref IRender target) {
        Painter.Paint(ref target);
        Painter.Paint(ref target);
    }
    public static i32 Width(in IRender target) => Painter.Measure(in target);
}
"#;
const RECORDER: &str = r#"
public sealed class Recorder : IRender {
    private i32 _width = 1;
    public readonly i32 Measure() => _width;
    public void Draw(i32 width) { _width += width; }
}
"#;
const SOURCES: &[(&str, &str)] = &[
    ("Graph.ys", GRAPH),
    ("Painter.ys", PAINTER),
    ("Recorder.ys", RECORDER),
    ("IRender.ys", CONTRACT),
];

#[test]
fn stateless_module_can_forward_scoped_interface() {
    let files = SOURCES
        .iter()
        .map(|(name, text)| NativeSource { name, text })
        .collect::<Vec<_>>();
    let mut reversed = files.clone();
    reversed.reverse();
    let dir = std::env::temp_dir().join(format!("yog-native-mod-loan-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for files in [&files, &reversed] {
        let g = lower_project(files).unwrap_or_else(|e| panic!("{e:#?}"));
        assert!(
            g.code.contains("fn ys_Paint(v_target: &mut dyn YsIRender)"),
            "{}",
            g.code
        );
        assert!(
            g.code
                .contains("fn ys_Render(v_target: &mut dyn YsIRender)"),
            "{}",
            g.code
        );
        assert!(g.code.contains("ys_Paint(&mut *v_target)"), "{}", g.code);
        assert!(g.code.contains("ys_Measure(&*v_target)"), "{}", g.code);
        assert!(!g.code.contains("Box<"), "{}", g.code);
        fs::write(
            &input,
            format!(
                "{}\n{}",
                g.code,
                r#"
            fn main() {
                let mut target=YsRecorder::new();
                for i in 0..15 {
                    assert_eq!(ys_Width(&target), 1 << (2*i));
                    ys_Render(&mut target);
                }
                assert_eq!(ys_Width(&target), 1 << 30);
            }
        "#
            ),
        )
        .unwrap();
        for flags in [&[][..], &["-O"][..]] {
            let r = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
                .args(["--edition=2024", "-D", "warnings"])
                .args(flags)
                .arg(&input)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
            assert!(Command::new(&exe).status().unwrap().success());
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mod_loan_preserves_state_through_two_calls_on_real_jvm() {
    let Some(result) = support::run(
        SOURCES,
        r#"
      ((java.util.function.Supplier<String>)() -> {
        var target=new t.RecorderScript.Recorder();
        for(int i=0;i<15;i++) {
          if(t.GraphScript.Graph.Width(target)!=(1<<(2*i))) return "state";
          t.GraphScript.Graph.Render(new dev.yog.script.Ref<t.IRenderScript.IRender>(target));
        }
        return t.GraphScript.Graph.Width(target)==(1<<30) ? "PASS" : "final";
      }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn module_interface_loans_reject_unchecked_access_and_export() {
    for text in [
        "mod Bad { public static void Run(in IRender target) { target.Draw(1); } }",
        "mod Bad { public static void Run(in IRender target) { Painter.Paint(ref target); } }",
        "mod Bad { public static IRender Run(in IRender target) => target; }",
        "mod Bad { [Provide(\"test:bad\")] public static i32 Run(in IRender target) => target.Measure(); }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "IRender.ys",
                    text: CONTRACT
                },
                NativeSource {
                    name: "Painter.ys",
                    text: PAINTER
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
}
