//! An authored mod can delegate lifecycle phases to a native Script service
//! without allocating, copying, or consuming the host callbacks.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const LIFECYCLE: &str = r#"
mod Lifecycle {
    public static void Setup(i32 count, Action<i32> phase, Action ready) {
        if (count > 0) {
            phase(count);
            Setup(count - 1, phase, ready);
        } else { ready(); }
    }
    private static void Hidden(Action phase) { phase(); }
    public static void Two(Action a, Action b) { a(); b(); }
    public static void Ordered(Action a, i32 value) { if (value > 0) { a(); } }
}
"#;
const MOD: &str = r#"
mod Mod {
    public static void Register(i32 count, Action<i32> phase, Action ready) {
        phase(99);
        Lifecycle.Setup(count, phase, ready);
        phase(100);
        Lifecycle.Setup(count, phase, ready);
        ready();
    }
}
"#;

#[test]
fn native_mod_forwards_exact_callbacks_and_preserves_recursive_order() {
    let output = lower_project(&[
        NativeSource {
            name: "Lifecycle.ys",
            text: LIFECYCLE,
        },
        NativeSource {
            name: "Mod.ys",
            text: MOD,
        },
    ])
    .unwrap()
    .code;
    assert!(output.contains("__yog_callback_Setup("));
    assert!(output.contains("&mut *v_phase"));
    assert!(!output.contains("Box<"));
    let dir = std::env::temp_dir().join(format!("yog-native-mod-forward-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    fs::write(
        &input,
        format!(
            "{output}\n{}",
            r#"
fn main() {
    use std::cell::RefCell;
    for count in 0..=32 {
        let trace = RefCell::new(Vec::new());
        ys_Register(count, |n| trace.borrow_mut().push(n), || trace.borrow_mut().push(0));
        let expected = std::iter::once(99).chain((1..=count).rev()).chain([0,100])
            .chain((1..=count).rev()).chain([0,0]).collect::<Vec<_>>();
        assert_eq!(trace.into_inner(), expected);
    }
    for failure in 0..13 {
        let trace = RefCell::new(Vec::new());
        let mark = |n| {
            let mut trace = trace.borrow_mut();
            trace.push(n);
            assert_ne!(trace.len()-1, failure);
        };
        let expected = [99,4,3,2,1,0,100,4,3,2,1,0,0];
        let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ys_Register(4, &mark, || mark(0));
        }));
        assert!(result.is_err());
        assert_eq!(&*trace.borrow(), &expected[..=failure]);
    }
}
"#
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let build = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&exe).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn callbacks_forward_with_same_effects_on_real_jvm() {
    let Some(result) = support::run(
        &[("Lifecycle.ys", LIFECYCLE), ("Mod.ys", MOD)],
        r#"((java.util.function.Supplier<String>) () -> {
            for(int count=0; count<=32; count++) {
                var trace = new java.util.ArrayList<Integer>();
                t.ModScript.Mod.Register(count, n -> trace.add(n), () -> trace.add(0));
                var want = new java.util.ArrayList<Integer>();
                want.add(99);
                for(int n=count; n>0; n--) want.add(n);
                want.add(0); want.add(100);
                for(int n=count; n>0; n--) want.add(n);
                want.add(0); want.add(0);
                if(!trace.equals(want)) return trace.toString();
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn native_mod_forwarding_refuses_aliases_private_targets_and_evaluation_reordering() {
    for source in [
        "mod Bad { public static void Run(Action f) { Lifecycle.Two(f, f); } }",
        "mod Bad { public static void Run(Action a) { Lifecycle.Hidden(a); } }",
        "mod Bad { public static void Run(Action a) { Lifecycle.Ordered(a, 1); } }",
        "mod Bad { public static void Run(Action a) { let other = a; Lifecycle.Two(a, other); } }",
        "mod Bad { public static void Run(Action a, Action b) { Lifecycle.Two(a, () => b()); } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Lifecycle.ys",
                    text: LIFECYCLE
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
