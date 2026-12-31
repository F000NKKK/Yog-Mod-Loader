mod support;

use std::{fs, process::Command};

use yog_script_build::native::{NativeSource, lower_project};

const SIGNAL: &str = r#"
mod Signal {
    public static u8 Clamp(u8 level) => (i32)level > 15 ? (u8)15 : level;
    private static i32 Bias(i32 value) => value + 1;
    public static i32 Twice(i32 value) => Bias(Bias(value));
    public static bool Names(string first, string second) => first == second;
    public static string? Error(bool fail) {
        if (fail) { return "@世界"; }
        return null;
    }
    private static string? PrivateError(bool fail) => Error(fail);
    public static string? CheckError(bool fail) => PrivateError(fail);
}
"#;

const BUS: &str = r#"
mod Bus {
    public static u8 Send(u8 value) => Signal.Clamp(value);
    public static i32 Check(i32 value) => Signal.Twice(value);
    public static bool Text(string value) => Signal.Names(value, "@世界");
    public static string? Forward(bool fail) => Signal.CheckError(fail);
    public static string? Local(bool fail) { let result = Signal.Error(fail); return result; }
    public static bool HasError(bool fail) { let result = Signal.Error(fail); return result != null; }
}
"#;

const CONSUMER: &str = r#"
public sealed class Consumer {
    public static string? Read(bool fail) => Signal.Error(fail);
    public readonly u8 Clamp(u8 level) => Signal.Clamp(level);
    public readonly string? Check(bool fail) => Signal.CheckError(fail);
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
        NativeSource {
            name: "Consumer.ys",
            text: CONSUMER,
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
    let consumer = YsConsumer::new();
    for value in 0u8..=255 {{
        assert_eq!(ys_Send(value), value.min(15));
        assert_eq!(consumer.ys_Clamp(value), value.min(15));
    }}
    for value in [-100i32, 0, 100] {{ assert_eq!(ys_Check(value), value + 2); }}
    assert!(ys_Text("@世界"));
    assert!(!ys_Text(""));
    for fail in [false, true] {{
        assert_eq!(ys_Forward(fail).as_deref(), fail.then_some("@世界"));
        assert_eq!(ys_Local(fail).as_deref(), fail.then_some("@世界"));
        assert_eq!(ys_HasError(fail), fail);
        assert_eq!(YsConsumer::ys_Read(fail).as_deref(), fail.then_some("@世界"));
        assert_eq!(consumer.ys_Check(fail).as_deref(), fail.then_some("@世界"));
    }}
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
fn stateless_calls_do_not_grant_private_or_unchecked_class_access() {
    for source in [
        "mod Consumer { public static i32 Read() => Signal.Bias(1); }",
        "mod Consumer { public static string? Read() => Signal.PrivateError(true); }",
        "mod Consumer { public static string? Read() { let owned = Signal.Error(true); let alias = owned; return alias; } }",
        "public sealed class Consumer { public static string? Read() => Signal.PrivateError(true); }",
        "public sealed class Consumer { public readonly i32 Read() => Signal.Bias(1); }",
        "public class Consumer { public static u8 Read(u8 n) => Signal.Clamp(n); }",
        "mod Consumer { public static i32 Read() => Missing.Other(1); }",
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
        &[
            ("Signal.ys", SIGNAL),
            ("Bus.ys", BUS),
            ("Consumer.ys", CONSUMER),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            var consumer = new t.ConsumerScript.Consumer();
            for(int n=0;n<256;n++) {
                if(t.BusScript.Bus.Send(n)!=Math.min(n,15) || consumer.Clamp(n)!=Math.min(n,15)) return "byte";
            }
            if(t.BusScript.Bus.Check(100)!=102 || !t.BusScript.Bus.Text("@世界") || t.BusScript.Bus.Text("")) return "value";
            for(boolean fail:new boolean[]{false,true}) {
                String expected=fail?"@世界":null;
                if(!java.util.Objects.equals(t.BusScript.Bus.Forward(fail),expected) ||
                   !java.util.Objects.equals(t.BusScript.Bus.Local(fail),expected) ||
                   t.BusScript.Bus.HasError(fail)!=fail ||
                   !java.util.Objects.equals(t.ConsumerScript.Consumer.Read(fail),expected) ||
                   !java.util.Objects.equals(consumer.Check(fail),expected)) return "nullable";
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}

#[test]
fn stateless_void_services_execute_in_order_without_an_instance() {
    let source = r#"
mod SignalService {
    private static void RequireDivisor(i32 value) {
        let quotient = 1 / value;
        if (quotient == 0) { return; }
    }
    public static void Sequence(i32 value) {
        RequireDivisor(value);
        RequireDivisor(value + 1);
    }
}
"#;
    let caller = r#"
mod CableService {
    public static void Step(i32 value) {
        SignalService.Sequence(value);
        SignalService.Sequence(value + 2);
    }
}
"#;
    let output = lower_project(&[
        NativeSource {
            name: "SignalService.ys",
            text: source,
        },
        NativeSource {
            name: "CableService.ys",
            text: caller,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    let dir = std::env::temp_dir().join(format!("yog-native-void-service-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("main.rs");
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(&src, format!("{}\nfn main() {{ ys_Step(40); for value in [-3,-2,-1,0] {{ assert!(std::panic::catch_unwind(|| ys_Step(value)).is_err()); }} }}", output.code)).unwrap();
    for flags in [&[][..], &["-O"][..]] {
        let rustc = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&src)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            rustc.status.success(),
            "{}",
            String::from_utf8_lossy(&rustc.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
    for rejected in [
        "mod Consumer { public static void Read(i32 value) { SignalService.RequireDivisor(value); } }",
        "public sealed class Consumer { public static void Read(i32 value) { SignalService.Sequence(value); } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "SignalService.ys",
                    text: source
                },
                NativeSource {
                    name: "Consumer.ys",
                    text: rejected
                },
            ])
            .is_err(),
            "{rejected}"
        );
    }
}

#[test]
fn same_member_names_in_independent_domains_preserve_jvm_dispatch() {
    let Some(value) = support::run(
        &[
            (
                "First.ys",
                r#"mod First {
                    const i32 Bias = 3;
                    private static i32 Adjust(i32 n) => n + Bias;
                    public static i32 Read(i32 n) => Adjust(n);
                }"#,
            ),
            (
                "Second.ys",
                r#"mod Second {
                    const i32 Bias = 7;
                    private static i32 Adjust(i32 n) => n - Bias;
                    public static i32 Read(i32 n) => Adjust(n);
                }"#,
            ),
            (
                "Caller.ys",
                r#"mod Caller {
                    public static i32 Total(i32 n) => First.Read(n) + Second.Read(n);
                }"#,
            ),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            for (int n=-2000;n<=2000;n++) {
                if (t.FirstScript.First.Read(n)!=n+3 ||
                    t.SecondScript.Second.Read(n)!=n-7 ||
                    t.CallerScript.Caller.Total(n)!=2*n-4) return "dispatch";
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(value, "PASS");
}
