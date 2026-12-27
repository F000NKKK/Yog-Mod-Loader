//! A native mod calls the existing Rust functions directly through checked
//! callback parameters. Test a separately compiled native crate and caller.
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower, lower_project};

#[test]
fn rust_callbacks_are_ordered_and_reusable_without_a_bus() {
    let source = r#"
mod Lifecycle {
    public static void Tick(Action input, Action step, Action output, bool enabled) {
        input();
        if (enabled) {
            step();
        }
        output.Invoke();
    }
    public static void Repeat(Action<i32> handler, i32 count) {
        for (let mut i = 0; i < count; i += 1) {
            handler(i);
        }
    }
    public static i32 Transform(Func<i32,i32> map, i32 value) => map(value);
    public static void Once(Action handler) => handler();
}
"#;
    let generated = lower("Lifecycle.ys", source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.providers().is_empty());
    assert!(generated.code.contains("impl FnMut() -> ()"));
    assert!(generated.code.contains("impl FnMut(i32) -> i32"));
    assert!(!generated.code.contains("yog_api") && !generated.code.contains("Box"));
    let dir = std::env::temp_dir().join(format!("yog-callbacks-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let code = dir.join("Lifecycle.g.rs");
    let lib = dir.join("liblifecycle.rlib");
    let caller = dir.join("caller.rs");
    let exe = dir.join(format!("caller{}", std::env::consts::EXE_SUFFIX));
    fs::write(&code, generated.code).unwrap();
    fs::write(
        &caller,
        r#"
use std::cell::RefCell;
use lifecycle::{ys_Tick,ys_Repeat,ys_Transform,ys_Once};
fn main() {
    let seen = RefCell::new(Vec::new());
    ys_Tick(|| seen.borrow_mut().push(1), || seen.borrow_mut().push(2),
            || seen.borrow_mut().push(3), true);
    ys_Tick(|| seen.borrow_mut().push(1), || panic!("disabled step"),
            || seen.borrow_mut().push(3), false);
    assert_eq!(seen.into_inner(), [1,2,3,1,3]);
    let mut total = 0;
    ys_Repeat(|value| total += value, 100);
    assert_eq!(total,4950);
    ys_Repeat(|_| panic!("empty"),0);
    assert_eq!(ys_Transform(|value| value+7,93),100);
    let mut count=0;
    ys_Once(|| count+=1);
    assert_eq!(count,1);
}
"#,
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "--crate-type=rlib",
                "--crate-name=lifecycle",
            ])
            .args(flags)
            .arg(&code)
            .arg("-o")
            .arg(&lib)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings", "--extern"])
            .arg(format!("lifecycle={}", lib.display()))
            .args(flags)
            .arg(&caller)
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
}

#[test]
fn callbacks_cannot_escape_or_become_erased_wire_parameters() {
    for source in [
        "mod M { public static Action Leak(Action f) => f; }",
        "mod M { public static void Store(Action f) { let other = f; other(); } }",
        "mod M { [Provide(\"m:bad\")] public static i32 Export(Action f) { f(); return 1; } }",
        "mod M { public static void Bad(Action<i32[]> f) { } }",
        "public class Action { public void Invoke() { } } mod M { public static void Bad(Action f) { f.Invoke(); } }",
    ] {
        assert!(lower("Bad.ys", source).is_err(), "{source}");
    }
}

#[test]
fn same_named_user_actions_are_not_host_callbacks() {
    let source = NativeSource {
        name: "Usage.ys",
        text: "mod M { public static void Bad(Action f) { f.Invoke(); } }",
    };
    let shadow = NativeSource {
        name: "Fake.ys",
        text: "public sealed class Action { public void Invoke() { } }",
    };
    let err = lower_project(&[source, shadow])
        .err()
        .expect("shadowed Action cannot cross as a host callback");
    assert!(
        err.iter()
            .any(|e| e.message.contains("unsupported native type: Action")),
        "{err:#?}"
    );
}
