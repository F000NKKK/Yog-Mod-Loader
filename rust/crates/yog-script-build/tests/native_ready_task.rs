//! Real rustc and JVM execute the same ready-task source. Pending or
//! potentially failing work must not be lowered by the ready-only pass.

mod support;

use std::process::Command;
use yog_script_build::native::{NativeSource, lower, lower_project};

const SOURCE: &str = include_str!("fixtures/native_async/ReadyWork.ys");

#[test]
fn ready_tasks_eagerly_complete_and_can_be_read_twice() {
    let code = lower("ReadyWork.ys", SOURCE).unwrap().code;
    let other = SOURCE.replace("ReadyWork", "OtherWork");
    let combined = lower_project(&[
        NativeSource {
            name: "ReadyWork.ys",
            text: SOURCE,
        },
        NativeSource {
            name: "OtherWork.ys",
            text: &other,
        },
    ])
    .unwrap()
    .code;
    assert_eq!(combined.matches("pub struct YogTask<T>").count(), 1);
    assert!(combined.contains("pub struct YsOtherWork"));
    assert!(!code.contains("async fn"));
    for (index, output) in [code, combined].into_iter().enumerate() {
        let dir = std::env::temp_dir().join(format!("yog-ready-{}-{index}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("main.rs");
        std::fs::write(
            &source,
            format!(
                r#"{output}
fn main() {{
    let task = YsReadyWork::ys_Twice(21);
    assert!(task.is_completed());
    assert!(task.is_completed_successfully());
    assert!(!task.is_faulted());
    assert_eq!(std::mem::size_of::<YogTask<i32>>(), std::mem::size_of::<i32>());
    assert_eq!(std::mem::size_of::<YogTask<i64>>(), std::mem::size_of::<i64>());
    assert_eq!(task.result(), 42);
    assert_eq!(task.result(), 42);
    assert_eq!(YsReadyWork::ys_Twice(i32::MAX).result(), -2);
    let task = YsReadyWork::ys_Repeat(5_000_000_000);
    assert!(task.is_completed());
    assert_eq!(task.result(), 10_000_000_000);
    assert_eq!(task.result(), 10_000_000_000);
    assert_eq!(YsReadyWork::ys_Repeat(i64::MAX).result(), -2);
    let work = YsReadyWork::new(8_000_000_000);
    let result = work.ys_ReadTwice();
    assert!(result.is_completed());
    assert_eq!(result.result(), 16_000_000_000);
    assert_eq!(result.result(), 16_000_000_000);
}}
"#
            ),
        )
        .unwrap();
        let binary = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        for options in [&[][..], &["-O"][..]] {
            let build = Command::new(&rustc)
                .args(["--edition=2024", "-D", "warnings"])
                .args(options)
                .arg(&source)
                .arg("-o")
                .arg(&binary)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&build.stderr),
                output
            );
            assert!(Command::new(&binary).status().unwrap().success());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn ready_tasks_match_jvm_eager_and_repeated_observation() {
    let Some(result) = support::run(
        &[("ReadyWork.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var task = t.ReadyWorkScript.ReadyWork.Twice(21);
        boolean success = task.IsCompletedSuccessfully() && task.Result() == 42 && task.Result() == 42;
        success &= t.ReadyWorkScript.ReadyWork.Twice(Integer.MAX_VALUE).Result() == -2;
        var longTask = t.ReadyWorkScript.ReadyWork.Repeat(5_000_000_000L);
        success &= longTask.IsCompletedSuccessfully() && longTask.Result() == 10_000_000_000L && longTask.Result() == 10_000_000_000L;
        success &= t.ReadyWorkScript.ReadyWork.Repeat(Long.MAX_VALUE).Result() == -2;
        var work = new t.ReadyWorkScript.ReadyWork(8_000_000_000L);
        var read = work.ReadTwice();
        success &= read.IsCompletedSuccessfully() && read.Result() == 16_000_000_000L && read.Result() == 16_000_000_000L;
        return success ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn ready_only_lowering_refuses_pending_and_faulting_work() {
    for body in [
        "await Task.Yield(); return 1;",
        "return await Task.Run(() => 1);",
        "return await Task.FromResult(1 / n);",
        "return await Task.FromResult(checked(n + 1));",
        "let mut value = n; value += 1; return await Task.FromResult(value);",
        "let task = Task.FromResult(n); let alias = task; return await alias;",
    ] {
        let source = format!(
            "using System.Threading.Tasks; public sealed class UnsafeWork {{ public static async Task<i32> Run(i32 n) {{ {body} }} }}"
        );
        let diagnostics = lower("UnsafeWork.ys", &source)
            .err()
            .expect("unsupported ready task");
        assert!(
            diagnostics
                .iter()
                .any(|d| d.to_string().contains("native ready task")
                    || d.to_string().contains("native await")),
            "{source}: {diagnostics:?}"
        );
    }
    let shadow = "public sealed class Task { public static i32 FromResult(i32 n) => n; }";
    assert!(
        lower_project(&[
            NativeSource {
                name: "Task.ys",
                text: shadow
            },
            NativeSource {
                name: "ReadyWork.ys",
                text: SOURCE
            }
        ])
        .is_err()
    );
}
