//! A real checked Yog Script source, generated as Rust state machines and
//! linked against the source-built runtime rather than a published crate.
mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project, lower_project_with_runtime};

const SOURCE: &str = include_str!("fixtures/native_async/PendingWork.ys");

#[test]
fn pending_tasks_require_an_explicit_runtime_link() {
    let source = [NativeSource {
        name: "PendingWork.ys",
        text: SOURCE,
    }];
    assert!(lower_project(&source).is_err());
    let code = lower_project_with_runtime(&source).unwrap().code;
    assert!(code.contains("::yog_script_runtime::Task::start(async move"));
    assert!(code.contains("observe().await?"));
    assert_eq!(code.matches("pub const fn yog_scheduler_plan").count(), 1);
    assert_eq!(code.matches("pub struct YogTask<T>").count(), 1);
    let other = SOURCE.replace("PendingWork", "OtherPendingWork");
    let combined = lower_project_with_runtime(&[
        source[0],
        NativeSource {
            name: "OtherPendingWork.ys",
            text: &other,
        },
    ])
    .unwrap()
    .code;
    assert_eq!(
        combined.matches("pub const fn yog_scheduler_plan").count(),
        1
    );
    assert_eq!(combined.matches("pub struct YogTask<T>").count(), 1);
    assert!(combined.contains("pub struct YsOtherPendingWork"));

    for method in [
        "public static async Task<i32> Run(Task<i32> input) { await Task.Yield(); return await input; }",
        "public readonly async Task<i32> Run(Task<i32> input) => await input;",
        "public static async Task<i32> Run(Task<i32> input) { let mut n = await input; n += 1; return n; }",
    ] {
        let source = format!(
            "using System.Threading.Tasks; public sealed class UnsafePending {{ {method} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "UnsafePending.ys",
                text: &source
            }])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn pending_frames_are_eager_and_resume_on_the_native_scheduler() {
    let code = lower_project_with_runtime(&[NativeSource {
        name: "PendingWork.ys",
        text: SOURCE,
    }])
    .unwrap()
    .code;
    let work = std::env::temp_dir().join(format!("yog-pending-frame-{}", std::process::id()));
    std::fs::create_dir_all(work.join("src")).unwrap();
    let runtime = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-script-runtime")
        .canonicalize()
        .unwrap();
    std::fs::write(work.join("Cargo.toml"), format!(
        "[package]\nname = \"yog-pending-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[dependencies]\nyog-script-runtime = {{ path = {:?} }}\n",
        runtime.display().to_string()
    )).unwrap();
    std::fs::write(
        work.join("src/main.rs"),
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_async/pending_driver.rs.txt")
        ),
    )
    .unwrap();
    let workspace_lock = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    std::fs::copy(workspace_lock, work.join("Cargo.lock")).unwrap();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    for flags in [&[][..], &["--release"][..]] {
        let output = Command::new(&cargo)
            .current_dir(&work)
            .env("CARGO_TARGET_DIR", work.join("target"))
            .env("RUSTFLAGS", "-D warnings")
            .args(["run", "--offline", "--quiet"])
            .args(flags)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            code
        );
    }
    std::fs::remove_dir_all(&work).unwrap();
}

#[test]
fn pending_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[("PendingWork.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var gate = new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var output = t.PendingWorkScript.PendingWork.Twice(gate.Task(), 3);
        if (output.IsCompleted()) return "completed early";
        gate.SetResult(21);
        if (output.Result() != 45 || output.Result() != 45) return "result";
        var ready = t.PendingWorkScript.PendingWork.Twice(t.PendingWorkScript.PendingWork.Ready(7), 2);
        if (!ready.IsCompletedSuccessfully() || ready.Result() != 16) return "eager";
        var first = new dev.yog.script.threading.tasks.TaskCompletionSource1<Long>();
        var second = new dev.yog.script.threading.tasks.TaskCompletionSource1<Long>();
        var combined = t.PendingWorkScript.PendingWork.Combine(first.Task(), second.Task());
        second.SetResult(5L);
        if (combined.IsCompleted()) return "wrong order";
        first.SetResult(Long.MAX_VALUE);
        if (combined.Result() != Long.MIN_VALUE + 4L) return "wrapping";
        var fault = new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var failed = t.PendingWorkScript.PendingWork.Twice(fault.Task(), 0);
        fault.SetException(new dev.yog.script.Error("upstream"));
        for (int attempt = 0; attempt < 2; attempt++) {
            try { failed.Result(); return "fault lost"; }
            catch (RuntimeException ex) {
                if (!failed.IsFaulted() || !String.valueOf(failed.failureOf()).contains("upstream")) return "wrong fault";
            }
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
