//! A scoped loan is a view of one canonical interface, regardless of type spelling.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const CONTRACT: &str = "namespace Graphics; public interface ICanvas { readonly i32 Measure(); }";
const RECORDER: &str =
    "public sealed class Recorder : Graphics.ICanvas { public readonly i32 Measure() => 73; }";
const CALLERS: &[&str] = &[
    "mod Painter { public static i32 Read(in Graphics.ICanvas target) => target.Measure(); }",
    "using Graphics; mod Painter { public static i32 Read(in ICanvas target) => target.Measure(); }",
    "using Canvas = Graphics.ICanvas; mod Painter { public static i32 Read(in Canvas target) => target.Measure(); }",
];

#[test]
fn explicit_namespace_and_alias_use_same_checked_slot() {
    let dir = std::env::temp_dir().join(format!("yog-qualified-interface-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let mut baseline = None;
    for caller in CALLERS {
        let code = lower_project(&[
            NativeSource {
                name: "Painter.ys",
                text: caller,
            },
            NativeSource {
                name: "ICanvas.ys",
                text: CONTRACT,
            },
            NativeSource {
                name: "Recorder.ys",
                text: RECORDER,
            },
        ])
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
        assert!(code.contains("dyn YsICanvas"), "{code}");
        // File offsets intentionally differ between the three spellings.
        let normalized = code
            .lines()
            .map(|line| {
                if let Some(source) = line.strip_prefix("/*yog-source:") {
                    source.split_once("*/").unwrap().1
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(expected) = &baseline {
            assert_eq!(expected, &normalized);
        } else {
            baseline = Some(normalized);
        }
        fs::write(
            &input,
            format!("{code}\nfn main() {{ assert_eq!(ys_Read(&YsRecorder::new()), 73); }}"),
        )
        .unwrap();
        let r = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings", "-O"])
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        assert!(Command::new(&exe).status().unwrap().success());
        let Some(jvm) = support::run(
            &[
                ("Painter.ys", caller),
                ("ICanvas.ys", CONTRACT),
                ("Recorder.ys", RECORDER),
            ],
            "t.PainterScript.Painter.Read(new t.RecorderScript.Recorder())",
        ) else {
            continue;
        };
        assert_eq!(jvm, "73");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unrelated_namespace_does_not_bind_same_short_name() {
    let bad = "mod Bad { public static i32 Read(in Other.ICanvas target) => target.Measure(); }";
    assert!(
        lower_project(&[
            NativeSource {
                name: "Bad.ys",
                text: bad
            },
            NativeSource {
                name: "ICanvas.ys",
                text: CONTRACT
            }
        ])
        .is_err()
    );
}
