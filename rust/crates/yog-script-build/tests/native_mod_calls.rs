mod support;

use std::{fs, process::Command};

use yog_script_build::native::{NativeSource, lower_project};

const SIGNAL: &str = r#"
mod Signal {
    public static u8 Clamp(u8 level) => (i32)level > 15 ? (u8)15 : level;
    private static i32 Bias(i32 value) => value + 1;
    public static i32 Twice(i32 value) => Bias(Bias(value));
    public static bool Names(string first, string second) => first == second;
}
"#;

const BUS: &str = r#"
mod Bus {
    public static u8 Send(u8 value) => Signal.Clamp(value);
    public static i32 Check(i32 value) => Signal.Twice(value);
    public static bool Text(string value) => Signal.Names(value, "@世界");
}
"#;

#[test]
fn stateless_mod_calls_use_selected_native_functions_with_stable_symbols() {
    let output = lower_project(&[
        NativeSource {
            name: "Signal.ys",
            text: SIGNAL,
        },
        NativeSource {
            name: "Bus.ys",
            text: BUS,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!output.requires_sdk());
    assert!(output.code.contains("ys_Clamp("));
    assert!(output.code.contains("ys_Bias(ys_Bias("));
    let dir = std::env::temp_dir().join(format!("yog-native-mod-calls-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        format!(
            r#"{}
fn main() {{
    for value in 0u8..=255 {{ assert_eq!(ys_Send(value), value.min(15)); }}
    for value in [-100i32, 0, 100] {{ assert_eq!(ys_Check(value), value + 2); }}
    assert!(ys_Text("@世界"));
    assert!(!ys_Text(""));
}}
"#,
            output.code
        ),
    )
    .unwrap();
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stateless_calls_do_not_grant_private_or_locked_class_access() {
    for source in [
        "mod Consumer { public static i32 Read() => Signal.Bias(1); }",
        "public sealed class Consumer { public static u8 Read(u8 n) => Signal.Clamp(n); }",
        "mod Consumer { public static i32 Read() => Missing.Other(1); }",
        "mod Consumer { public static u8 Clamp(u8 n) => n; }",
        "mod Signal { public static i32 Other(i32 n) => n; }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Signal.ys",
                    text: SIGNAL
                },
                NativeSource {
                    name: "Consumer.ys",
                    text: source
                },
            ])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn same_authored_stateless_module_calls_execute_on_the_jvm() {
    let Some(value) = support::run(
        &[("Signal.ys", SIGNAL), ("Bus.ys", BUS)],
        r#"((java.util.function.Supplier<String>) () -> {
            for(int n=0;n<256;n++) if(t.BusScript.Bus.Send(n)!=Math.min(n,15)) return "byte";
            if(t.BusScript.Bus.Check(100)!=102 || !t.BusScript.Bus.Text("@世界") || t.BusScript.Bus.Text("")) return "value";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}
