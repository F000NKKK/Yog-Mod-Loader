//! A real checked Yog Script source, generated as Rust state machines and
//! linked against the source-built runtime rather than a published crate.
mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project, lower_project_with_runtime};

const SOURCE: &str = include_str!("fixtures/native_async/PendingWork.ys");

#[test]
fn pending_tasks_select_runtime_automatically() {
    let source = [NativeSource {
        name: "PendingWork.ys",
        text: SOURCE,
    }];
    assert!(lower_project(&source).is_ok());
    let code = lower_project_with_runtime(&source).unwrap().code;
    assert!(code.contains("::yog_script_runtime::Task::start(async move"));
    assert!(code.contains("observe_value().await?"));
    assert!(code.contains("let v_alias = v_input.clone();"));
    assert!(code.contains("let v_same = v_alias.clone();"));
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
        "public readonly async Task<i32> Run(Task<i32> input) => await input;",
        "public static async Task<i32> Run(Task<i32> input) { let mut n = await input; n /= 0; return n; }",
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
    run_native(
        "PendingWork.ys",
        SOURCE,
        include_str!("fixtures/native_async/pending_driver.rs.txt"),
    );
}

fn run_native(name: &str, source: &str, driver: &str) {
    run_native_project(name, &[NativeSource { name, text: source }], driver);
}

fn run_native_project(name: &str, sources: &[NativeSource<'_>], driver: &str) {
    let code = lower_project(sources)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let work =
        std::env::temp_dir().join(format!("yog-pending-frame-{}-{name}", std::process::id()));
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
            "{code}\n{}\n{driver}",
            include_str!("fixtures/native_async/driver_support.rs.txt")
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
        if !output.stdout.is_empty() {
            eprint!("{}", String::from_utf8_lossy(&output.stdout));
        }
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
        if (t.PendingWorkScript.PendingWork.ReadyAlias(Integer.MAX_VALUE).Result() != -2) return "ready alias";
        var aliased = new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var child = t.PendingWorkScript.PendingWork.ChildAlias(aliased.Task(),3);
        if (child.IsCompleted()) return "alias early";
        aliased.SetResult(21);
        if (child.Result() != 90 || child.Result() != 90) return "alias child";
        var first = new dev.yog.script.threading.tasks.TaskCompletionSource1<Long>();
        var second = new dev.yog.script.threading.tasks.TaskCompletionSource1<Long>();
        var combined = t.PendingWorkScript.PendingWork.Combine(first.Task(), second.Task());
        second.SetResult(5L);
        if (combined.IsCompleted()) return "wrong order";
        first.SetResult(Long.MAX_VALUE);
        if (combined.Result() != Long.MIN_VALUE + 4L) return "wrapping";
        var input=new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var promoted=t.PendingWorkScript.PendingWork.Promote(input.Task(),Long.MAX_VALUE,-1);
        if(promoted.IsCompleted())return "promoted early";
        input.SetResult(-9);
        long expected=((Long.MAX_VALUE-9L)<<-1)^(-9L);
        if(promoted.Result()!=expected||promoted.Result()!=expected)return "promoted result";
        var mixedFault=new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var mixed=t.PendingWorkScript.PendingWork.Promote(mixedFault.Task(),1,7);
        mixedFault.SetException(new dev.yog.script.Error("promoted"));
        try{mixed.Result();return "promoted fault lost";}catch(RuntimeException expectedFailure){if(!mixed.IsFaulted())return "promoted fault status";}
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

const TIMED: &str = include_str!("fixtures/native_async/TimedWork.ys");

#[test]
fn literal_delay_selects_timer_driver_without_a_child_task() {
    let source = NativeSource {
        name: "TimedWork.ys",
        text: TIMED,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[
        source,
        NativeSource {
            name: "PendingWork.ys",
            text: SOURCE,
        },
    ])
    .unwrap()
    .code;
    assert_eq!(code.matches("pub const fn yog_scheduler_plan").count(), 1);
    assert!(code.contains("DriverPlan::Timers"));
    for nanos in [125_000_000_u64, 5_000_000, 60_000_000_000] {
        assert!(
            code.contains(&format!("Duration::from_nanos({nanos})")),
            "{code}"
        );
    }
    assert_eq!(code.matches("Task::<()>::await_delay(").count(), 4);
    for method in [
        "public readonly async Task<i32> Run() { await Task.Delay(1s); return 1; }",
        "public static async Task<i32> Run() { await Task.Delay(1t); return 1; }",
    ] {
        let source =
            format!("using System.Threading.Tasks; public sealed class Unsupported {{ {method} }}");
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &source
            }])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn timed_frames_run_on_two_workers() {
    run_native(
        "TimedWork.ys",
        TIMED,
        include_str!("fixtures/native_async/timed_driver.rs.txt"),
    );
}

#[test]
fn timed_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[("TimedWork.ys", TIMED)],
        r#"((java.util.function.Supplier<String>) () -> {
        long start = System.nanoTime();
        var task = t.TimedWorkScript.TimedWork.After(20);
        if (task.Result() != 41 || task.Result() != 41) return "result";
        if (System.nanoTime() - start < 240_000_000L) return "early timer";
        var gate = new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var next = t.TimedWorkScript.TimedWork.AfterInput(gate.Task());
        if (next.IsCompleted()) return "input ignored";
        gate.SetResult(25);
        if (next.Result() != 26 || next.Result() != 26) return "resume";
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CANCELLABLE: &str = include_str!("fixtures/native_async/CancellableWork.ys");

#[test]
fn explicit_cancellation_checks_use_the_runtime_token() {
    let source = NativeSource {
        name: "CancellableWork.ys",
        text: CANCELLABLE,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("DriverPlan::Compute"));
    assert_eq!(
        code.matches(".throw_if_cancellation_requested()?;").count(),
        3
    );
    assert!(!code.contains("CancellationSource::new"));
    assert_eq!(code.matches("Task::start(async move").count(), 1);
    let shadowed = r#"using System.Threading.Tasks;
        public readonly sealed class CancellationToken {
            public readonly void ThrowIfCancellationRequested() {}
            public static async Task<i32> Check(CancellationToken token) {
                token.ThrowIfCancellationRequested(); return 1;
            }
        }"#;
    assert!(
        lower_project_with_runtime(&[NativeSource {
            name: "Work.ys",
            text: shadowed
        }])
        .is_err()
    );
    run_native(
        "CancellableWork.ys",
        CANCELLABLE,
        include_str!("fixtures/native_async/cancellation_driver.rs.txt"),
    );
}

#[test]
fn explicit_cancellation_checks_match_jvm_control_flow() {
    let Some(result) = support::run(
        &[("CancellableWork.ys", CANCELLABLE)],
        r#"((java.util.function.Supplier<String>) () -> {
            var source = new dev.yog.script.threading.CancellationTokenSource();
            var gate = new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
            var task = t.CancellableWorkScript.CancellableWork.Check(gate.Task(), source.Token());
            if (task.IsCompleted()) return "completed early";
            source.Cancel();
            if (task.IsCompleted() || gate.Task().IsCompleted()) return "implicit cancellation";
            gate.SetResult(42);
            for (int attempt = 0; attempt < 2; attempt++) {
                try { task.Result(); return "not cancelled"; }
                catch (RuntimeException ex) {
                    if (!task.IsCanceled() || task.IsFaulted() || !String.valueOf(task.failureOf()).contains("cancelled")) return "wrong error";
                }
            }
            var none = dev.yog.script.threading.CancellationToken.None();
            if (t.CancellableWorkScript.CancellableWork.CheckReady(20, none).Result() != 21) return "default";
            var linked = dev.yog.script.threading.CancellationTokenSource.Linked(none, source.Token());
            var rejected = t.CancellableWorkScript.CancellableWork.CheckReady(20, linked.Token());
            if (!rejected.IsCompleted() || rejected.IsCompletedSuccessfully()) return "late linked cancellation";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CANCELLABLE_DELAY: &str = include_str!("fixtures/native_async/CancellableDelayWork.ys");

#[test]
fn cancellable_delay_fuses_into_the_timer_frame_and_uses_the_existing_token() {
    let source = NativeSource {
        name: "CancellableDelayWork.ys",
        text: CANCELLABLE_DELAY,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("DriverPlan::Timers"));
    assert_eq!(code.matches("await_cancellable_delay(").count(), 3);
    assert!(!code.contains("CancellationSource::new"));
    for method in [
        "public static async Task<i32> Run(Seconds delay, CancellationToken token) { await Task.Delay(delay + 1s, token); return 1; }",
        "public static async Task<i32> Run(CancellationToken token) { let source = CancellationTokenSource.Linked(token, token); let mut alias = source; alias.Cancel(); return 1; }",
    ] {
        let source = format!(
            "using System.Threading; using System.Threading.Tasks; public sealed class Unsupported {{ {method} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &source
            }])
            .is_err(),
            "{source}"
        );
    }
    run_native(
        "CancellableDelayWork.ys",
        CANCELLABLE_DELAY,
        include_str!("fixtures/native_async/cancellable-delay-driver.rs.txt"),
    );
}

#[test]
fn cancellable_delay_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[("CancellableDelayWork.ys", CANCELLABLE_DELAY)],
        include_str!("fixtures/native_async/cancellable-delay-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CHANNEL_WORK: &str = include_str!("fixtures/native_async/ChannelWork.ys");

#[test]
fn channel_awaits_share_the_compiled_frame_and_compute_driver() {
    let source = NativeSource {
        name: "ChannelWork.ys",
        text: CHANNEL_WORK,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("DriverPlan::Compute"));
    assert_eq!(code.matches("Task::start(async move").count(), 5);
    assert_eq!(code.matches(".read().await?").count(), 3);
    assert_eq!(code.matches(".write(").count(), 2);
    assert_eq!(code.matches(".wait_to_read().await").count(), 1);
    assert!(!code.contains("Channel::bounded"));
    for method in [
        "public readonly async Task<i32> Run(ChannelReader<i32> reader) => await reader.ReadAsync();",
        "public static async Task<i32> Run(ChannelReader<i32> reader) { let task = reader.ReadAsync(); let mut alias = task; return await alias; }",
        "public static async Task<i32> Run(ChannelReader<i32> reader) => reader.Read();",
    ] {
        let source = format!(
            "using System.Threading.Channels; using System.Threading.Tasks; public sealed class Unsupported {{ {method} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &source
            }])
            .is_err(),
            "{source}"
        );
    }
    let shadowed = r#"using System.Threading.Tasks;
        public readonly sealed class ChannelReader<T> {
            public readonly Task<T> ReadAsync() { return Task.FromResult(default(T)); }
        }
        public sealed class Work {
            public static async Task<i32> Run(ChannelReader<i32> reader) => await reader.ReadAsync();
        }"#;
    assert!(
        lower_project_with_runtime(&[NativeSource {
            name: "Work.ys",
            text: shadowed
        }])
        .is_err()
    );
    run_native(
        "ChannelWork.ys",
        CHANNEL_WORK,
        include_str!("fixtures/native_async/channel-work-driver.rs.txt"),
    );
}

#[test]
fn channel_awaits_match_real_jvm() {
    let Some(result) = support::run(
        &[("ChannelWork.ys", CHANNEL_WORK)],
        include_str!("fixtures/native_async/channel-work-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CHANNEL_FACTORY: &str = include_str!("fixtures/native_async/ChannelFactoryWork.ys");

#[test]
fn native_channel_factories_create_shared_endpoints_inside_the_frame() {
    let source = NativeSource {
        name: "ChannelFactoryWork.ys",
        text: CHANNEL_FACTORY,
    };
    let _ = lower_project(&[source]).unwrap();
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("DriverPlan::Compute"));
    assert!(code.contains("Channel::<i32>::create_bounded("));
    assert!(code.contains("Channel::<i64>::unbounded()"));
    assert!(code.contains("v_channel.writer().write("));
    assert!(code.contains("v_channel.reader().read().await?"));
    assert!(code.contains("BoundedChannelFullMode::DropNewest"));
    assert!(code.contains("BoundedChannelFullMode::DropOldest"));
    assert!(code.contains("BoundedChannelFullMode::DropWrite"));
    assert_eq!(code.matches("Task::start(async move").count(), 12);
    assert!(code.contains("v_channel.clone()"));
    assert!(code.contains("v_reader.clone()"));
    assert!(code.contains("v_writer.clone()"));
    assert!(code.contains("i32::try_from(v_reader.count())"));
    assert!(code.contains("i32::try_from(v_channel.reader().count())"));
    for method in [
        "public static async Task<i32> Run(BoundedChannelFullMode mode) { let c = Channel.CreateBounded<i32>(1, mode); return await c.Reader.ReadAsync(); }",
        "public static async Task<i32> Run() { let c = Channel.CreateBounded<i32>(1); let pending = c.Reader.ReadAsync(); let mut alias = pending; return await alias; }",
    ] {
        let source = format!(
            "using System.Threading.Channels; using System.Threading.Tasks; public sealed class Unsupported {{ {method} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &source
            }])
            .is_err(),
            "{source}"
        );
    }
    run_native(
        "ChannelFactoryWork.ys",
        CHANNEL_FACTORY,
        include_str!("fixtures/native_async/channel-factory-driver.rs.txt"),
    );
}

#[test]
fn authored_channel_factories_match_real_jvm() {
    let Some(result) = support::run(
        &[("ChannelFactoryWork.ys", CHANNEL_FACTORY)],
        include_str!("fixtures/native_async/channel-factory-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CHANNEL_TASKS: &str = include_str!("fixtures/native_async/ChannelTaskWork.ys");

#[test]
fn materialized_channel_operations_remain_eager_and_repeatably_observable() {
    let source = NativeSource {
        name: "ChannelTaskWork.ys",
        text: CHANNEL_TASKS,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains(".read_task()"));
    assert!(code.contains(".wait_to_read_task()"));
    assert!(code.contains(".write_task("));
    assert!(code.contains(".read().await?"));
    assert!(code.contains("v_pending.is_completed_successfully()"));
    assert!(code.contains("v_pending.observe_value().await?"));
    assert!(code.contains("DriverPlan::Compute"));
    run_native(
        "ChannelTaskWork.ys",
        CHANNEL_TASKS,
        include_str!("fixtures/native_async/channel-task-driver.rs.txt"),
    );
}

#[test]
fn materialized_channel_operations_match_real_jvm() {
    let Some(result) = support::run(
        &[("ChannelTaskWork.ys", CHANNEL_TASKS)],
        include_str!("fixtures/native_async/channel-task-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const FLOAT_CHANNEL: &str = include_str!("fixtures/native_async/ChannelFloatWork.ys");

#[test]
fn native_binary32_tasks_and_channel_frames_preserve_bits_and_outcomes() {
    let source = NativeSource {
        name: "ChannelFloatWork.ys",
        text: FLOAT_CHANNEL,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source])
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("ChannelReader<f32>"));
    assert!(code.contains("Channel::<f32>::create_bounded("));
    assert!(code.contains("Task<f32>"));
    assert!(code.contains("DriverPlan::Compute"));
    assert!(!code.contains("as f64"));
    run_native(
        "ChannelFloatWork.ys",
        FLOAT_CHANNEL,
        include_str!("fixtures/native_async/channel-float-driver.rs.txt"),
    );
}

#[test]
fn binary32_tasks_and_channel_frames_match_real_jvm() {
    let Some(result) = support::run(
        &[("ChannelFloatWork.ys", FLOAT_CHANNEL)],
        include_str!("fixtures/native_async/channel-float-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const DYNAMIC_DELAY: &str = include_str!("fixtures/native_async/DynamicDelayWork.ys");

#[test]
fn dynamic_durations_use_typed_timer_frames_and_exact_cancellation() {
    let source = NativeSource {
        name: "DynamicDelayWork.ys",
        text: DYNAMIC_DELAY,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("DriverPlan::Timers"));
    for intrinsic in [
        "await_seconds(",
        "await_time_span(",
        "await_cancellable_seconds(",
        "await_cancellable_time_span(",
    ] {
        assert!(code.contains(intrinsic), "{code}");
    }
    assert!(code.contains("v_delay: ::yog_script_runtime::TimeSpan"));
    let shadowed = r#"
        using System.Threading.Tasks;
        public sealed class TimeSpan {}
        public sealed class Work {
            public static async Task<i32> Run(TimeSpan delay) { await Task.Delay(delay); return 1; }
        }
    "#;
    assert!(
        lower_project_with_runtime(&[NativeSource {
            name: "Work.ys",
            text: shadowed
        }])
        .is_err()
    );
    assert!(code.contains("Duration::from_nanos(0)"));
    run_native(
        "DynamicDelayWork.ys",
        DYNAMIC_DELAY,
        include_str!("fixtures/native_async/dynamic-delay-driver.rs.txt"),
    );
}

#[test]
fn dynamic_durations_match_real_jvm() {
    let Some(result) = support::run(
        &[("DynamicDelayWork.ys", DYNAMIC_DELAY)],
        include_str!("fixtures/native_async/dynamic-delay-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const DELAY_TASKS: &str = include_str!("fixtures/native_async/DelayTaskWork.ys");

#[test]
fn materialized_timers_start_independently_and_validate_synchronously() {
    let source = NativeSource {
        name: "DelayTaskWork.ys",
        text: DELAY_TASKS,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("DriverPlan::Timers"));
    for intrinsic in [
        "start_seconds(",
        "start_cancellable_time_span(",
        "start_cancellable_seconds(",
        "start_cancellable_delay(",
        "start_time_span(",
        "start_delay(",
    ] {
        assert!(code.contains(intrinsic), "{code}");
    }
    let detached = code
        .split("fn ys_Detached")
        .nth(1)
        .unwrap()
        .split("fn ys_PreCancelled")
        .next()
        .unwrap();
    assert!(!detached.contains("Task::start(async move"), "{detached}");
    assert!(detached.contains("start_cancellable_seconds") && detached.contains("})()"));
    run_native(
        "DelayTaskWork.ys",
        DELAY_TASKS,
        include_str!("fixtures/native_async/delay-task-driver.rs.txt"),
    );
}

#[test]
fn materialized_timers_match_real_jvm() {
    let Some(result) = support::run(
        &[("DelayTaskWork.ys", DELAY_TASKS)],
        include_str!("fixtures/native_async/delay-task-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const SOURCE_WORK: &str = include_str!("fixtures/native_async/CancellationSourceWork.ys");

#[test]
fn authored_source_owns_deadline_and_preserves_disposal_semantics() {
    let source = NativeSource {
        name: "CancellationSourceWork.ys",
        text: SOURCE_WORK,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source])
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("DriverPlan::Timers"));
    assert!(code.contains("ScriptCancellationSource::new()"));
    assert!(code.contains("ScriptCancellationSource::linked("));
    let shadowed = r#"using System.Threading;
        using System.Threading.Tasks;
        public readonly sealed class CancellationTokenSource {
            public static CancellationTokenSource Linked(CancellationToken a, CancellationToken b) {
                return new CancellationTokenSource();
            }
            public static async Task<i32> Run(CancellationToken token) {
                let source = CancellationTokenSource.Linked(token, token);
                return 1;
            }
        }"#;
    assert!(
        lower_project_with_runtime(&[NativeSource {
            name: "ShadowedSource.ys",
            text: shadowed
        }])
        .is_err()
    );
    assert!(code.contains(".cancel_after("));
    assert!(code.contains(".dispose();"));
    assert!(code.contains("CancellationToken::none()"));
    let manual = code
        .split("fn ys_Manual")
        .nth(1)
        .unwrap()
        .split("fn ys_PreCancelled")
        .next()
        .unwrap();
    assert!(!manual.contains("Task::start(async move"), "{manual}");
    assert!(manual.contains(".cancel()?;"));
    run_native(
        "CancellationSourceWork.ys",
        SOURCE_WORK,
        include_str!("fixtures/native_async/cancellation-source-driver.rs.txt"),
    );
}

#[test]
fn authored_cancellation_sources_match_real_jvm() {
    let Some(result) = support::run(
        &[("CancellationSourceWork.ys", SOURCE_WORK)],
        include_str!("fixtures/native_async/cancellation-source-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn inspection_fragment_preserves_exact_pending_frame_after_prelude() {
    let source = NativeSource {
        name: "src/CancellationSourceWork.ys",
        text: SOURCE_WORK,
    };
    let generated = lower_project_with_runtime(&[source]).unwrap();
    let (name, fragment) = generated.fragments().next().unwrap();
    assert_eq!(name, source.name);
    assert!(fragment.contains("fn ys_AcrossLinkedGate"));
    assert!(!fragment.contains("pub const fn yog_scheduler_plan"));
    assert!(generated.code.contains(fragment));
}

const COMPLETION_WORK: &str = include_str!("fixtures/native_async/CompletionSourceWork.ys");

#[test]
fn authored_completion_sources_preserve_eager_shared_terminal_state() {
    let source = NativeSource {
        name: "CompletionSourceWork.ys",
        text: COMPLETION_WORK,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source])
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("ScriptCompletionSource::<i32>::new()"));
    assert!(code.contains("ScriptCompletionSource::<()>::new()"));
    assert!(code.contains("DriverPlan::Compute"));
    assert!(code.contains(".try_set_exception(\"broken\")"));
    assert!(code.contains("v_message: ::std::string::String"));
    assert!(code.contains("v_error = v_message.as_str()"));
    assert!(code.contains("v_gate.observe_completion().await?;"));
    for body in [
        "let source = new TaskCompletionSource<i32>(); let alias = source; return 0;",
        "let source = new TaskCompletionSource<i32>(); source.SetException(new Error(\"bad\" + \"message\")); return 0;",
        "let error = new Error(\"bad\"); return error.Message.Length;",
        "let source = new TaskCompletionSource<i32>(); let error = new Error(\"bad\"); source.SetException(error); return error.Message.Length;",
    ] {
        let unsupported = format!(
            "using System.Threading.Tasks; public sealed class Unsupported {{ public static async Task<i32> Run() {{ {body} }} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &unsupported
            }])
            .is_err()
        );
    }
    let shadowed = r#"using System.Threading.Tasks;
        public sealed class Error(string message) {}
        public sealed class Work {
            public static async Task<i32> Run() {
                let source = new TaskCompletionSource<i32>();
                source.SetException(new Error("not bundled"));
                return 0;
            }
        }
    "#;
    assert!(
        lower_project_with_runtime(&[NativeSource {
            name: "Work.ys",
            text: shadowed
        }])
        .is_err()
    );
    run_native(
        "CompletionSourceWork.ys",
        COMPLETION_WORK,
        include_str!("fixtures/native_async/completion-source-driver.rs.txt"),
    );
}

#[test]
fn authored_completion_sources_match_real_jvm() {
    let Some(result) = support::run(
        &[("CompletionSourceWork.ys", COMPLETION_WORK)],
        include_str!("fixtures/native_async/completion-source-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[path = "native_task_join/tests.rs"]
mod task_join;

const SEMAPHORE_WORK: &str = include_str!("fixtures/native_async/SemaphoreWork.ys");

#[test]
fn semaphore_uses_the_same_eager_materialized_task_runtime() {
    let source = [NativeSource {
        name: "SemaphoreWork.ys",
        text: SEMAPHORE_WORK,
    }];
    lower_project(&source).unwrap();
    let code = lower_project_with_runtime(&source).unwrap().code;
    assert!(code.contains("let v_other = v_gate.clone();"), "{code}");
    assert!(code.contains("let v_second = v_other.clone();"), "{code}");
    assert!(code.contains("let v_signal = v_token.clone();"), "{code}");
    assert!(code.contains("let v_same = v_signal.clone();"), "{code}");
    assert!(code.contains(".wait_async()"), "{code}");
    assert!(code.contains(".acquire().await?"), "{code}");
    assert!(code.contains(".wait_async_cancellable(&"), "{code}");
    assert!(code.contains(".acquire_cancellable(&"), "{code}");
    assert!(code.contains(".release(1i32)?"), "{code}");
    assert!(!code.contains("DriverPlan::Timers"), "{code}");
    run_native(
        "SemaphoreWork.ys",
        SEMAPHORE_WORK,
        include_str!("fixtures/native_async/semaphore-driver.rs.txt"),
    );
}

#[test]
fn semaphore_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[("SemaphoreWork.ys", SEMAPHORE_WORK)],
        include_str!("fixtures/native_async/semaphore-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn semaphore_lowering_refuses_shadowed_contract_and_mutable_alias() {
    for source in [
        "using System.Threading.Tasks; public sealed class Semaphore { public Task WaitAsync() => Task.CompletedTask; } public sealed class Use { public static async Task<i32> Read(Semaphore gate) { await gate.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Semaphore gate) { let mut other = gate; await other.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(CancellationToken token) { let mut alias = token; return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Semaphore gate) { let alias = gate; alias = new Semaphore(1); await alias.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Semaphore gate) { gate.Wait(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class CancellationToken {} public sealed class Use { public static async Task<i32> Read(Semaphore gate, CancellationToken token) { await gate.WaitAsync(token); return 1; } }",
    ] {
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Use.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn cooperative_yield_is_compute_only_and_shares_saved_completion() {
    let source = include_str!("fixtures/native_async/YieldWork.ys");
    let code = lower_project(&[NativeSource {
        name: "YieldWork.ys",
        text: source,
    }])
    .unwrap()
    .code;
    assert!(code.contains("DriverPlan::Compute"), "{code}");
    assert_eq!(
        code.matches("::yog_script_runtime::Task::<()>::await_yield().await?")
            .count(),
        3,
        "{code}"
    );
    assert_eq!(
        code.matches("::yog_script_runtime::Task::<()>::start_yield()")
            .count(),
        1,
        "{code}"
    );
    assert!(!code.contains("await_delay"), "{code}");
    run_native(
        "YieldWork.ys",
        source,
        include_str!("fixtures/native_async/yield_driver.rs.txt"),
    );
}

#[test]
fn cooperative_yield_same_authored_source_on_jvm() {
    let Some(result) = support::run(
        &[(
            "YieldWork.ys",
            include_str!("fixtures/native_async/YieldWork.ys"),
        )],
        r#"((java.util.function.Supplier<String>) () -> {
            var direct = t.YieldWorkScript.YieldWork.Direct(10);
            var saved = t.YieldWorkScript.YieldWork.Saved(10);
            if(direct.Result()!=11||saved.Result()!=12||saved.Result()!=12)return "saved or direct";
            var gate=new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
            var gated=t.YieldWorkScript.YieldWork.Gated(gate.Task());
            if(gated.IsCompleted())return "gate completed early";
            gate.SetResult(10);
            return gated.Result()==13&&gated.Result()==13?"PASS":"gate value";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CHANNEL_TRY_READ: &str = include_str!("fixtures/native_async/ChannelTryReadWork.ys");

#[test]
fn native_immediate_channel_read_preserves_nullable_and_lazy_fallback() {
    let source = NativeSource {
        name: "ChannelTryReadWork.ys",
        text: CHANNEL_TRY_READ,
    };
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains(".try_read()"));
    assert!(code.contains(".is_none()"));
    assert!(code.contains(".is_some()"));
    assert!(code.contains("match v_reader.try_read()"));
    assert!(!code.contains(".read_task()"));
    run_native(
        "ChannelTryReadWork.ys",
        CHANNEL_TRY_READ,
        include_str!("fixtures/native_async/channel-try-read-driver.rs.txt"),
    );
}

#[test]
fn immediate_channel_read_matches_real_jvm() {
    let Some(result) = support::run(
        &[("ChannelTryReadWork.ys", CHANNEL_TRY_READ)],
        include_str!("fixtures/native_async/channel-try-read-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CHANNEL_ITERATION: &str = include_str!("fixtures/native_async/ChannelIterationWork.ys");

#[test]
fn native_channel_iteration_fuses_receives_and_retains_scalar_frame_state() {
    let source = NativeSource {
        name: "ChannelIterationWork.ys",
        text: CHANNEL_ITERATION,
    };
    let code = lower_project_with_runtime(&[source])
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("while let Some(v_value) = ys_reader.read_next().await"));
    assert!(code.contains("let mut v_total = 0i32"));
    assert!(code.contains("let ys_reader = &v_channel.reader()"));
    assert!(code.contains("break;"));
    assert!(code.contains("continue;"));
    assert!(code.contains("return Ok(v_value);"));
    assert!(code.contains("if let Some(v_value) = ys_reader.read_next().await"));
    assert!(!code.contains(".read_task()"));
    assert!(code.contains("DriverPlan::Compute"));
    run_native(
        "ChannelIterationWork.ys",
        CHANNEL_ITERATION,
        include_str!("fixtures/native_async/channel-iteration-driver.rs.txt"),
    );
}

#[test]
fn channel_iteration_matches_real_jvm() {
    let Some(result) = support::run(
        &[("ChannelIterationWork.ys", CHANNEL_ITERATION)],
        include_str!("fixtures/native_async/channel-iteration-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn channel_iteration_does_not_infer_arbitrary_async_iterators_or_escaping_state() {
    for method in [
        "public static async Task<i32> Run(IAsyncEnumerable<i32> items) { let mut n = 0; await foreach (let x in items) { n += x; } return n; }",
        "public static async Task<i32> Run(ChannelReader<i32> reader) { let items = reader.ReadAllAsync(); let mut n = 0; await foreach (let x in items) { n += x; } return n; }",
        "public static async Task<i64> Run(ChannelReader<i32> reader) { await foreach (let value in reader.ReadAllAsync()) { return value; } return 0i64; }",
        "public static async Task<i64> Run(ChannelReader<i32> reader) { await foreach (i64 value in reader.ReadAllAsync()) { return value; } return 0i64; }",
        "public static async Task<i32> Run(ChannelReader<i32> reader) { let mut value = reader.TryRead(); return value ?? 0; }",
    ] {
        let source = format!(
            "using System.Threading.Channels; using System.Threading.Tasks; public sealed class Unsupported {{ {method} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &source,
            }])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
#[ignore = "local generated channel traversal benchmark with allocation counting"]
fn local_native_channel_iteration_cost() {
    run_native(
        "ChannelIterationWork.ys",
        CHANNEL_ITERATION,
        include_str!("fixtures/native_async/channel-iteration-bench.rs.txt"),
    );
}

const CHANNEL_CANCELLATION: &str = include_str!("fixtures/native_async/ChannelCancellationWork.ys");

#[test]
fn native_channel_cancellation_binds_token_and_fuses_each_receive() {
    let code = lower_project_with_runtime(&[NativeSource {
        name: "ChannelCancellationWork.ys",
        text: CHANNEL_CANCELLATION,
    }])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("ys_reader.read_next_cancellable(ys_token).await?"));
    assert!(code.contains("let ys_token = &v_token"));
    assert!(!code.contains(".read_task()"));
    run_native(
        "ChannelCancellationWork.ys",
        CHANNEL_CANCELLATION,
        include_str!("fixtures/native_async/channel-cancellation-driver.rs.txt"),
    );
}

#[test]
fn channel_cancellation_matches_real_jvm() {
    let Some(result) = support::run(
        &[("ChannelCancellationWork.ys", CHANNEL_CANCELLATION)],
        include_str!("fixtures/native_async/channel-cancellation-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const BRANCH_WORK: &str = include_str!("fixtures/native_async/BranchWork.ys");

#[test]
fn native_async_branch_returns_share_a_single_result_frame() {
    let code = lower_project_with_runtime(&[NativeSource {
        name: "BranchWork.ys",
        text: BRANCH_WORK,
    }])
    .unwrap()
    .code;
    assert!(code.contains("break 'ys_result"));
    assert!(code.contains("let ys_result = 'ys_result:"));
    assert_eq!(code.matches("Task::start(async move").count(), 4);
    assert!(!code.contains(".read_task()"));
    run_native(
        "BranchWork.ys",
        BRANCH_WORK,
        include_str!("fixtures/native_async/branch-driver.rs.txt"),
    );
}

#[test]
fn async_branch_returns_match_real_jvm() {
    let Some(result) = support::run(
        &[("BranchWork.ys", BRANCH_WORK)],
        include_str!("fixtures/native_async/branch-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const WHILE_WORK: &str = include_str!("fixtures/native_async/WhileWork.ys");

#[test]
fn scalar_while_reuses_enclosing_native_frame() {
    let code = lower_project_with_runtime(&[NativeSource {
        name: "WhileWork.ys",
        text: WHILE_WORK,
    }])
    .unwrap()
    .code;
    assert_eq!(code.matches("Task::start(async move").count(), 3);
    assert!(code.contains("break 'ys_result"));
    assert!(!code.contains(".read_task()"));
    run_native(
        "WhileWork.ys",
        WHILE_WORK,
        include_str!("fixtures/native_async/while-driver.rs.txt"),
    );
}

#[test]
fn scalar_while_matches_real_jvm() {
    let Some(result) = support::run(
        &[("WhileWork.ys", WHILE_WORK)],
        include_str!("fixtures/native_async/while-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const STEPPED_WORK: &str = include_str!("fixtures/native_async/SteppedWork.ys");

#[test]
fn scalar_stepped_loops_reuse_enclosing_native_frame() {
    let code = lower_project_with_runtime(&[NativeSource {
        name: "SteppedWork.ys",
        text: STEPPED_WORK,
    }])
    .unwrap()
    .code;
    assert_eq!(code.matches("Task::start(async move").count(), 3);
    assert!(code.contains("break '_ys_step_"));
    assert!(code.contains("break '_ys_loop_"));
    assert!(!code.contains(".read_task()"));
    run_native(
        "SteppedWork.ys",
        STEPPED_WORK,
        include_str!("fixtures/native_async/stepped-driver.rs.txt"),
    );
}

#[test]
fn scalar_stepped_loops_match_real_jvm() {
    let Some(result) = support::run(
        &[("SteppedWork.ys", STEPPED_WORK)],
        include_str!("fixtures/native_async/stepped-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CANCELLABLE_RECEIVE: &str = include_str!("fixtures/native_async/CancellableReceiveWork.ys");

#[test]
fn cancellable_receive_has_direct_and_eager_native_paths() {
    let code = lower_project_with_runtime(&[NativeSource {
        name: "CancellableReceiveWork.ys",
        text: CANCELLABLE_RECEIVE,
    }])
    .unwrap()
    .code;
    assert!(code.contains(".read_cancellable(&v_token).await?"));
    assert!(code.contains(".wait_to_read_cancellable(&v_token).await?"));
    assert!(code.contains(".read_task_cancellable(&v_token)"));
    assert!(code.contains(".wait_to_read_task_cancellable(&v_token)"));
    run_native(
        "CancellableReceiveWork.ys",
        CANCELLABLE_RECEIVE,
        include_str!("fixtures/native_async/cancellable-receive-driver.rs.txt"),
    );
}

#[test]
fn cancellable_receive_matches_real_jvm() {
    let Some(result) = support::run(
        &[("CancellableReceiveWork.ys", CANCELLABLE_RECEIVE)],
        include_str!("fixtures/native_async/cancellable-receive-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CANCELLABLE_WRITE: &str = include_str!("fixtures/native_async/CancellableWriteWork.ys");

#[test]
fn cancellable_writer_has_direct_and_eager_native_paths() {
    let code = lower_project_with_runtime(&[NativeSource {
        name: "CancellableWriteWork.ys",
        text: CANCELLABLE_WRITE,
    }])
    .unwrap()
    .code;
    assert!(code.contains(".write_cancellable(v_item, &v_token).await?"));
    assert!(code.contains(".write_task_cancellable(v_item, &v_token)"));
    run_native(
        "CancellableWriteWork.ys",
        CANCELLABLE_WRITE,
        include_str!("fixtures/native_async/cancellable-write-driver.rs.txt"),
    );
}

#[test]
fn cancellable_writer_matches_real_jvm() {
    let Some(result) = support::run(
        &[("CancellableWriteWork.ys", CANCELLABLE_WRITE)],
        include_str!("fixtures/native_async/cancellable-write-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const VOID_SOURCE: &str = r#"
using System.Threading.Tasks;
public sealed class PendingVoid {
    public static async Task Wait(Task input) {
        let alias = input;
        await alias;
        await input;
    }
    public static async Task Conditional(Task input, bool skip) {
        if (skip) { return; }
        await input;
    }
}
"#;

#[test]
fn pending_void_tasks_propagate_completion_fault_and_cancellation() {
    run_native(
        "PendingVoid.ys",
        VOID_SOURCE,
        r#"
const PLAN: SchedulerPlan = yog_scheduler_plan(NonZeroUsize::new(2).unwrap());
fn main() {
    assert_eq!(PLAN.drivers, DriverPlan::Compute);
    let scheduler = Scheduler::from_plan(PLAN).unwrap();
    let input = TaskCompletionSource::new();
    let output = scheduler.with_context(|| YsPendingVoid::ys_Wait(input.task()));
    assert!(!output.is_completed());
    input.try_set_result(());
    assert_eq!(*wait(output.observe()).unwrap(), ());
    assert_eq!(*wait(output.observe()).unwrap(), ());
    let input = TaskCompletionSource::new();
    let skipped = scheduler.with_context(|| YsPendingVoid::ys_Conditional(input.task(), true));
    assert_eq!(*wait(skipped.observe()).unwrap(), ());
    assert!(!input.task().is_completed());
    let observed = scheduler.with_context(|| YsPendingVoid::ys_Conditional(input.task(), false));
    assert!(!observed.is_completed());
    let error = TaskError::fault("upstream");
    input.try_set_error(error.clone());
    assert_eq!(wait(observed.observe()).unwrap_err(), error);
    let input = TaskCompletionSource::new();
    let canceled = scheduler.with_context(|| YsPendingVoid::ys_Wait(input.task()));
    input.try_cancel();
    assert_eq!(wait(canceled.observe()).unwrap_err(), TaskError::Cancelled);
    scheduler.shutdown(Duration::from_secs(1));
}
"#,
    );
}

#[test]
fn pending_void_tasks_match_real_jvm() {
    let Some(result) = support::run(
        &[("PendingVoid.ys", VOID_SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
            var input = new dev.yog.script.threading.tasks.TaskCompletionSource();
            var output = t.PendingVoidScript.PendingVoid.Wait(input.Task());
            if (output.IsCompleted()) return "completed early";
            input.SetResult(); output.Wait(); output.Wait();
            if (!output.IsCompletedSuccessfully()) return "not successful";
            var gate = new dev.yog.script.threading.tasks.TaskCompletionSource();
            var skipped = t.PendingVoidScript.PendingVoid.Conditional(gate.Task(), true);
            skipped.Wait();
            if (!skipped.IsCompletedSuccessfully() || gate.Task().IsCompleted()) return "skip";
            var fault = t.PendingVoidScript.PendingVoid.Conditional(gate.Task(), false);
            gate.SetException(new dev.yog.script.Error("upstream"));
            try { fault.Wait(); return "fault missing"; } catch (RuntimeException expected) {}
            if (!fault.IsFaulted()) return "fault state";
            var cancel = new dev.yog.script.threading.tasks.TaskCompletionSource();
            var canceled = t.PendingVoidScript.PendingVoid.Wait(cancel.Task());
            cancel.SetCanceled();
            try { canceled.Wait(); return "cancel missing"; } catch (RuntimeException expected) {}
            if (!canceled.IsCanceled()) return "cancel state";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const CALL_WORK: &str = include_str!("fixtures/native_async/CallWork.ys");

#[test]
fn same_class_async_calls_preserve_shared_tasks_and_faults() {
    run_native(
        "CallWork.ys",
        CALL_WORK,
        include_str!("fixtures/native_async/call-work-driver.rs.txt"),
    );
}

#[test]
fn same_class_async_calls_match_real_jvm() {
    let Some(result) = support::run(
        &[("CallWork.ys", CALL_WORK)],
        r#"((java.util.function.Supplier<String>) () -> {
        if(t.CallWorkScript.CallWork.PassReady(41).Result()!=42) return "ready";
        var gate=new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var result=t.CallWorkScript.CallWork.Chain(gate.Task());
        var nested=t.CallWorkScript.CallWork.Nested(gate.Task());
        if(result.IsCompleted()||nested.IsCompleted()) return "early";
        gate.SetResult(10);
        if(result.Result()!=36||result.Result()!=36||nested.Result()!=15||gate.Task().Result()!=10) return "shared result";
        var fault=new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        if(t.CallWorkScript.CallWork.Choose(fault.Task(),false).Result()!=11) return "skip";
        fault.SetException(new dev.yog.script.Error("same-class fault"));
        var chosen=t.CallWorkScript.CallWork.Choose(fault.Task(),true);
        try{chosen.Result(); return "fault lost";}catch(RuntimeException expected){if(!chosen.IsFaulted())return "fault";}
        var cancel=new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
        var canceled=t.CallWorkScript.CallWork.Nested(cancel.Task());
        cancel.SetCanceled();
        try{canceled.Result();return "cancel lost";}catch(RuntimeException expected){if(!canceled.IsCanceled())return "cancel";}
        var completion=new dev.yog.script.threading.tasks.TaskCompletionSource();
        var output=t.CallWorkScript.CallWork.ChainVoid(completion.Task());
        var direct=t.CallWorkScript.CallWork.DirectVoid(completion.Task());
        if(output.IsCompleted()||direct.IsCompleted())return "void early";
        completion.SetResult();
        output.Wait(); output.Wait(); direct.Wait();
        if(!output.IsCompletedSuccessfully()||!direct.IsCompletedSuccessfully())return "void";
        return "ok";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

const TIMED_CALLS: &str = include_str!("fixtures/native_async/TimedCalls.ys");

#[test]
fn same_class_void_delay_calls_keep_static_timer_plan() {
    run_native(
        "TimedCalls.ys",
        TIMED_CALLS,
        r#"
const PLAN: SchedulerPlan = yog_scheduler_plan(NonZeroUsize::new(2).unwrap());
fn main() {
    assert_eq!(PLAN.drivers, DriverPlan::Timers);
    let scheduler = Scheduler::from_plan(PLAN).unwrap();
    let gate = TaskCompletionSource::new();
    let result = scheduler.with_context(|| YsTimedCalls::ys_RunAfter(gate.task(), 41));
    assert!(!result.is_completed());
    gate.try_set_result(());
    assert_eq!(*wait(result.observe()).unwrap(), 42);
    assert_eq!(*wait(result.observe()).unwrap(), 42);
    let pending = scheduler.with_context(YsTimedCalls::ys_SlowChain);
    assert!(!pending.is_completed());
    scheduler.shutdown(Duration::from_secs(1));
    assert_eq!(wait(pending.observe()).unwrap_err(), TaskError::Cancelled);
}
"#,
    );
}

#[test]
fn same_class_void_delay_matches_real_jvm() {
    let Some(result) = support::run(
        &[("TimedCalls.ys", TIMED_CALLS)],
        r#"((java.util.function.Supplier<String>) () -> {
        var gate=new dev.yog.script.threading.tasks.TaskCompletionSource();
        var result=t.TimedCallsScript.TimedCalls.RunAfter(gate.Task(),41);
        if(result.IsCompleted())return "early";
        gate.SetResult();
        return result.Result()==42&&result.Result()==42?"ok":"result";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

#[test]
fn same_class_async_calls_reject_unproven_signatures() {
    for source in [
        "public sealed class Bad { private static async Task<i32> Inner(i32 value) => await Task.FromResult(value); public static async Task<i32> Run() => await Inner(value: 1); }",
        "public sealed class Bad { private readonly async Task<i32> Inner(i32 value) => await Task.FromResult(value); public readonly async Task<i32> Run() => await Inner(1); }",
        "public sealed class Bad { private static async Task<i64> Inner(i64 value) => await Task.FromResult(value); public static async Task<i64> Run(i32 value) => await Inner(value); }",
    ] {
        let source = format!("using System.Threading.Tasks; {source}");
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Bad.ys",
                text: &source
            }])
            .is_err(),
            "{source}"
        );
    }
}

const ASYNC_MATH: &str = include_str!("fixtures/native_async/AsyncMath.ys");
const WORKER: &str = include_str!("fixtures/native_async/AsyncWorker.ys");
const COORDINATOR: &str = include_str!("fixtures/native_async/AsyncCoordinator.ys");

#[test]
fn cross_class_async_calls_preserve_shared_tasks_and_timer_plan() {
    run_native_project(
        "CrossAsync",
        &[
            NativeSource {
                name: "AsyncMath.ys",
                text: ASYNC_MATH,
            },
            NativeSource {
                name: "AsyncWorker.ys",
                text: WORKER,
            },
            NativeSource {
                name: "AsyncCoordinator.ys",
                text: COORDINATOR,
            },
        ],
        include_str!("fixtures/native_async/cross-async-driver.rs.txt"),
    );
}

#[test]
fn cross_class_async_calls_match_real_jvm() {
    let Some(result) = support::run(
        &[
            ("AsyncMath.ys", ASYNC_MATH),
            ("AsyncWorker.ys", WORKER),
            ("AsyncCoordinator.ys", COORDINATOR),
        ],
        include_str!("fixtures/native_async/cross-async-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

#[test]
fn cross_class_async_calls_reject_unproven_signatures() {
    for body in [
        "public static async Task<i32> Run(i32 value) => await AsyncMath.Next(value: value);",
        "public static async Task<i32> Run(i32 value) => await Other.Next(value);",
        "public static async Task<i32> Run(i32 value) => await AsyncMath.Next(value + 1L);",
    ] {
        let source = format!("using System.Threading.Tasks; public sealed class Bad {{ {body} }}");
        assert!(
            lower_project_with_runtime(&[
                NativeSource {
                    name: "Bad.ys",
                    text: &source
                },
                NativeSource {
                    name: "AsyncMath.ys",
                    text: ASYNC_MATH
                }
            ])
            .is_err(),
            "{source}"
        );
    }
}

const CHANNEL_WORKER: &str = include_str!("fixtures/native_async/AsyncChannelWorker.ys");
const CHANNEL_COORDINATOR: &str = include_str!("fixtures/native_async/AsyncChannelCoordinator.ys");

#[test]
fn cross_class_channel_handles_lower() {
    let code = lower_project_with_runtime(&[
        NativeSource {
            name: "AsyncChannelWorker.ys",
            text: CHANNEL_WORKER,
        },
        NativeSource {
            name: "AsyncChannelCoordinator.ys",
            text: CHANNEL_COORDINATOR,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("YsAsyncChannelWorker::ys_Send(v_writer.clone(), v_token.clone(), 11"));
    assert!(code.contains("YsAsyncChannelWorker::ys_Receive(v_reader.clone(), v_token.clone())"));
    assert!(
        code.contains("YsAsyncChannelWorker::ys_ReceiveRoot(v_channel.clone(), v_token.clone())")
    );
}

#[test]
fn cross_class_channel_handles_share_native_state() {
    run_native_project(
        "CrossChannel",
        &[
            NativeSource {
                name: "AsyncChannelWorker.ys",
                text: CHANNEL_WORKER,
            },
            NativeSource {
                name: "AsyncChannelCoordinator.ys",
                text: CHANNEL_COORDINATOR,
            },
        ],
        include_str!("fixtures/native_async/cross-channel-driver.rs.txt"),
    );
}

#[test]
fn cross_class_channel_handles_match_real_jvm() {
    let Some(result) = support::run(
        &[
            ("AsyncChannelWorker.ys", CHANNEL_WORKER),
            ("AsyncChannelCoordinator.ys", CHANNEL_COORDINATOR),
        ],
        include_str!("fixtures/native_async/cross-channel-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

#[test]
fn cross_class_channel_handles_reject_unproven_arguments() {
    for body in [
        "public static async Task<i32> Run(Channel<i64> channel, CancellationToken token) => await AsyncChannelWorker.ReceiveRoot(channel, token);",
        "public static async Task<i32> Run(Channel<i32> channel, CancellationToken token) => await AsyncChannelWorker.ReceiveRoot(channel: channel, token: token);",
    ] {
        let source = format!(
            "using System.Threading; using System.Threading.Channels; using System.Threading.Tasks; public sealed class Bad {{ {body} }}"
        );
        assert!(
            lower_project_with_runtime(&[
                NativeSource {
                    name: "Bad.ys",
                    text: &source
                },
                NativeSource {
                    name: "AsyncChannelWorker.ys",
                    text: CHANNEL_WORKER
                },
            ])
            .is_err(),
            "{source}"
        );
    }
}

const SEMAPHORE_WORKER: &str = include_str!("fixtures/native_async/AsyncSemaphoreWorker.ys");
const SEMAPHORE_COORDINATOR: &str =
    include_str!("fixtures/native_async/AsyncSemaphoreCoordinator.ys");

#[test]
fn cross_class_semaphore_handles_lower() {
    let code = lower_project_with_runtime(&[
        NativeSource {
            name: "AsyncSemaphoreWorker.ys",
            text: SEMAPHORE_WORKER,
        },
        NativeSource {
            name: "AsyncSemaphoreCoordinator.ys",
            text: SEMAPHORE_COORDINATOR,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(
        code.contains("YsAsyncSemaphoreWorker::ys_Acquire(v_gate.clone(), v_token.clone(), 10")
    );
    assert!(code.contains("YsAsyncSemaphoreWorker::ys_Release(v_gate.clone(), 1"));
}

#[test]
fn cross_class_semaphore_handles_share_native_state() {
    run_native_project(
        "CrossSemaphore",
        &[
            NativeSource {
                name: "AsyncSemaphoreWorker.ys",
                text: SEMAPHORE_WORKER,
            },
            NativeSource {
                name: "AsyncSemaphoreCoordinator.ys",
                text: SEMAPHORE_COORDINATOR,
            },
        ],
        include_str!("fixtures/native_async/cross-semaphore-driver.rs.txt"),
    );
}

#[test]
fn cross_class_semaphore_handles_match_real_jvm() {
    let Some(result) = support::run(
        &[
            ("AsyncSemaphoreWorker.ys", SEMAPHORE_WORKER),
            ("AsyncSemaphoreCoordinator.ys", SEMAPHORE_COORDINATOR),
        ],
        include_str!("fixtures/native_async/cross-semaphore-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

#[test]
fn cross_class_semaphore_handles_reject_unproven_arguments() {
    for body in [
        "public static async Task<i32> Run(Semaphore gate, CancellationToken token) => await AsyncSemaphoreWorker.Acquire(gate: gate, token: token, value: 1);",
        "public static async Task<i32> Run(CancellationToken token) => await AsyncSemaphoreWorker.Acquire(new Semaphore(1,1), token, 1);",
    ] {
        let source = format!(
            "using System.Threading; using System.Threading.Tasks; public sealed class Bad {{ {body} }}"
        );
        assert!(
            lower_project_with_runtime(&[
                NativeSource {
                    name: "Bad.ys",
                    text: &source
                },
                NativeSource {
                    name: "AsyncSemaphoreWorker.ys",
                    text: SEMAPHORE_WORKER
                },
            ])
            .is_err(),
            "{source}"
        );
    }
}

const ALIAS_WORK: &str = include_str!("fixtures/native_async/CancellationAliasWork.ys");

#[test]
fn immutable_source_aliases_borrow_the_same_cancellation_authority() {
    let source = NativeSource {
        name: "CancellationAliasWork.ys",
        text: ALIAS_WORK,
    };
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("let v_alias = &v_source;"));
    assert!(code.contains("let v_same = &v_alias;"));
    assert!(code.contains("let v_alias = &v_linked;"));
    assert!(!code.contains("v_source.clone()"));
    for body in [
        "let source = new CancellationTokenSource(); let mut alias = source; alias.Cancel(); return true;",
        "let source = new CancellationTokenSource(); let alias = move source; alias.Cancel(); return true;",
        "let a = new CancellationTokenSource(); let b = new CancellationTokenSource(); let alias = choose ? a : b; alias.Cancel(); return true;",
    ] {
        let rejected = format!(
            "using System.Threading; using System.Threading.Tasks; public sealed class Unsupported {{ public static async Task<bool> Run(bool choose) {{ {body} }} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &rejected
            }])
            .is_err(),
            "{rejected}"
        );
    }
    run_native(
        "CancellationAliasWork.ys",
        ALIAS_WORK,
        include_str!("fixtures/native_async/cancellation-alias-driver.rs.txt"),
    );
}

#[test]
fn immutable_cancellation_source_aliases_match_real_jvm() {
    let Some(result) = support::run(
        &[("CancellationAliasWork.ys", ALIAS_WORK)],
        include_str!("fixtures/native_async/cancellation-alias-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const BYTE_WORK: &str = include_str!("fixtures/native_async/ByteWork.ys");

#[test]
fn native_byte_tasks_channels_and_combinations_preserve_all_values() {
    let source = NativeSource {
        name: "ByteWork.ys",
        text: BYTE_WORK,
    };
    let code = lower_project_with_runtime(&[source])
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("Task<u8>"));
    assert!(code.contains("ChannelReader<u8>"));
    assert!(code.contains("ScriptCompletionSource::<u8>"));
    assert!(code.contains("Task::<u8>::when_all_values"));
    assert!(code.contains("Task::<u8>::when_any"));
    run_native(
        "ByteWork.ys",
        BYTE_WORK,
        include_str!("fixtures/native_async/byte-driver.rs.txt"),
    );
}

#[test]
fn byte_tasks_channels_and_combinations_match_real_jvm() {
    let Some(result) = support::run(
        &[("ByteWork.ys", BYTE_WORK)],
        include_str!("fixtures/native_async/byte-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const COORDINATE_RECORD: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE_RECORD: &str = include_str!("fixtures/native_record_lists/Sample.ys");
const READY_RECORD_WORK: &str = include_str!("fixtures/native_async/RecordReadyWork.ys");
const PENDING_RECORD_WORK: &str = include_str!("fixtures/native_async/RecordPendingWork.ys");

fn record_task_sources() -> [NativeSource<'static>; 4] {
    [
        NativeSource {
            name: "Coordinate.ys",
            text: COORDINATE_RECORD,
        },
        NativeSource {
            name: "Sample.ys",
            text: SAMPLE_RECORD,
        },
        NativeSource {
            name: "RecordReadyWork.ys",
            text: READY_RECORD_WORK,
        },
        NativeSource {
            name: "RecordPendingWork.ys",
            text: PENDING_RECORD_WORK,
        },
    ]
}

#[test]
fn copy_record_tasks_lower_without_erasing_the_payload() {
    let sources = record_task_sources();
    let ready = lower_project(&sources[..3]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!ready.requires_runtime());
    assert!(ready.code.contains("YogTask<YsSample>"));
    let pending = lower_project(&sources).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(pending.requires_runtime());
    assert!(
        pending
            .code
            .contains("::yog_script_runtime::Task<YsSample>")
    );
    assert!(pending.code.contains("observe_value().await?"));
    assert!(pending.code.contains("Task::<YsSample>::when_all_values"));
    assert!(pending.code.contains("Task::<YsSample>::when_any"));
    assert!(pending.code.contains("Vec::<YsSample>::from(["));
}

#[test]
fn copy_record_tasks_execute_in_native_debug_and_release() {
    let sources = record_task_sources();
    let code = lower_project(&sources[..3]).unwrap().code;
    let work = std::env::temp_dir().join(format!("yog-ready-record-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    std::fs::write(
        &source,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(std::mem::size_of::<YogTask<YsSample>>(),std::mem::size_of::<YsSample>());
    for x in [i32::MIN, -17, 0, 42, i32::MAX] {{
        let sample = YsSample::new(YsCoordinate::new(x,x.wrapping_neg()),9);
        let fallback = YsSample::new(YsCoordinate::new(7,8),10);
        let task = YsRecordReadyWork::ys_Ready(sample);
        assert!(task.is_completed_successfully());
        assert_eq!(task.result().ys_Position().ys_X(),x);
        assert_eq!(task.result().ys_Position().ys_Y(),x.wrapping_neg());
        assert_eq!(task.result().ys_Power(),9);
        assert_eq!(YsRecordReadyWork::ys_Choose(sample,fallback,true).result().ys_Power(),9);
        assert_eq!(YsRecordReadyWork::ys_Choose(sample,fallback,false).result().ys_Power(),10);
        assert_eq!(YsRecordReadyWork::ys_CopyLocal(sample,fallback).result().ys_Power(),10);
    }}
}}"#
        ),
    )
    .unwrap();
    for flags in [&[][..], &["-O"][..]] {
        let binary = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let output = Command::new("rustc")
            .arg("--edition=2024")
            .arg("-Dwarnings")
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .args(flags)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(binary).status().unwrap().success());
    }
    std::fs::remove_dir_all(&work).unwrap();
    run_native_project(
        "RecordPendingWork.ys",
        &sources,
        include_str!("fixtures/native_async/record-pending-driver.rs.txt"),
    );
}

#[test]
fn copy_record_tasks_match_real_jvm() {
    let sources = record_task_sources();
    let sources: Vec<_> = sources
        .iter()
        .map(|source| (source.name, source.text))
        .collect();
    let Some(result) = support::run(
        &sources,
        include_str!("fixtures/native_async/record-task-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn copy_record_tasks_refuse_unproven_payloads_and_operations() {
    let source = record_task_sources();
    for method in [
        "public static async Task<Sample[]> Run(Sample[] values) => await Task.FromResult<Sample[]>(values);",
        "public static async Task<i32> Run(Sample value, i32 divisor) => value.Power / divisor;",
        "public static async Task<Sample> Run(Sample value) { let values = await Task.WhenAll(Task.FromResult<Sample>(value)); values[0] = value; return values[0]; }",
        "public static async Task<Sample> Run(Sample value, i32 divisor) => new Sample(value.Position, value.Power / divisor);",
    ] {
        let text =
            format!("using System.Threading.Tasks; public sealed class Unsupported {{ {method} }}");
        let bad = NativeSource {
            name: "Unsupported.ys",
            text: &text,
        };
        assert!(
            lower_project(&[source[0], source[1], bad]).is_err(),
            "{method}"
        );
    }
}

const RECORD_CHANNEL_WORK: &str = include_str!("fixtures/native_async/RecordChannelWork.ys");

fn record_channel_sources() -> [NativeSource<'static>; 4] {
    [
        NativeSource {
            name: "Coordinate.ys",
            text: COORDINATE_RECORD,
        },
        NativeSource {
            name: "Sample.ys",
            text: SAMPLE_RECORD,
        },
        NativeSource {
            name: "RecordChannelWork.ys",
            text: RECORD_CHANNEL_WORK,
        },
        NativeSource {
            name: "RecordChannelPeer.ys",
            text: include_str!("fixtures/native_async/RecordChannelPeer.ys"),
        },
    ]
}

#[test]
fn copy_record_channels_lower_without_erasing_payload() {
    let code = lower_project(&record_channel_sources())
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("::yog_script_runtime::Channel::<YsSample>"));
    assert!(code.contains("::yog_script_runtime::ChannelReader<YsSample>"));
    assert!(code.contains("::yog_script_runtime::ChannelWriter<YsSample>"));
    assert!(code.contains("let ys_reader = &"));
    assert!(code.contains("read_next().await"));
    assert!(code.contains("read_task_cancellable"));
}

#[test]
fn copy_record_channels_execute_in_native_debug_and_release() {
    run_native_project(
        "RecordChannelWork.ys",
        &record_channel_sources(),
        include_str!("fixtures/native_async/record-channel-driver.rs.txt"),
    );
}

#[test]
fn copy_record_channels_match_real_jvm() {
    let source = record_channel_sources();
    let sources: Vec<_> = source
        .iter()
        .map(|source| (source.name, source.text))
        .collect();
    let Some(result) = support::run(
        &sources,
        include_str!("fixtures/native_async/record-channel-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn copy_record_channels_reject_unproven_payloads() {
    for body in [
        "public static async Task<Sample[]> Run(ChannelReader<Sample[]> reader) => await reader.ReadAsync();",
        "public static async Task<Unsupported> Run(ChannelReader<Unsupported> reader) => await reader.ReadAsync();",
        "public static async Task<Sample> Run(Channel<i32> channel) => await channel.Reader.ReadAsync();",
    ] {
        let text = format!(
            "using System.Threading.Channels; using System.Threading.Tasks; public sealed class Unsupported {{ {body} }}"
        );
        let bad = NativeSource {
            name: "Unsupported.ys",
            text: &text,
        };
        let source = record_channel_sources();
        assert!(
            lower_project(&[source[0], source[1], bad]).is_err(),
            "{body}"
        );
    }
}

#[test]
fn authored_pool_work_schedules_immutable_values_and_repeats_results() {
    let source = include_str!("fixtures/native_async/PoolWork.ys");
    let files = [
        NativeSource {
            name: "PoolSample.ys",
            text: include_str!("fixtures/native_async/PoolSample.ys"),
        },
        NativeSource {
            name: "PoolWork.ys",
            text: source,
        },
    ];
    let code = lower_project_with_runtime(&files)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("::yog_script_runtime::Task::run(move ||"));
    assert!(code.contains("DriverPlan::Compute"));
    for body in [
        "let mut value = 1; let task = Task.Run(() => value); value = 2; return await task;",
        "return await Task.Run(() => 1 / 0);",
    ] {
        let unsupported = format!(
            "using System.Threading.Tasks; public sealed class Unsupported {{ public static async Task<i32> Run() {{ {body} }} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &unsupported
            }])
            .is_err()
        );
    }
    run_native_project(
        "PoolWork.ys",
        &files,
        r#"
fn main() {
    let absent = YsPoolWork::ys_Immediate(3);
    assert!(absent.is_faulted());
    assert!(matches!(wait(absent.observe_value()), Err(TaskError::Fault(_))));
    let plan = yog_scheduler_plan(NonZeroUsize::new(2).unwrap());
    assert_eq!(plan, SchedulerPlan::new(NonZeroUsize::new(2).unwrap(), DriverPlan::Compute));
    let scheduler = Scheduler::from_plan(plan).unwrap();
    let gate = TaskCompletionSource::new();
    let pending = scheduler.with_context(|| YsPoolWork::ys_AfterGate(gate.task()));
    assert!(!pending.is_completed());
    gate.try_set_result(41);
    assert_eq!(wait(pending.observe_value()).unwrap(), 42);
    for n in [i32::MIN, -9, 0, 7, i32::MAX] {
        let first = scheduler.with_context(|| YsPoolWork::ys_RunValue(n));
        let second = scheduler.with_context(|| YsPoolWork::ys_Immediate(n));
        let detached = scheduler.with_context(|| YsPoolWork::ys_Detached(n));
        assert_eq!(wait(detached.observe_value()).unwrap(), n);
        let sample = YsPoolSample::new(n, n.wrapping_neg());
        let record = scheduler.with_context(|| YsPoolWork::ys_Record(sample));
        for _ in 0..2 {
            let item = wait(record.observe_value()).unwrap();
            assert_eq!(item.ys_X(), n.wrapping_add(1));
            assert_eq!(item.ys_Y(), n.wrapping_neg());
            assert_eq!(wait(first.observe_value()).unwrap(), n.wrapping_add(1).wrapping_mul(2));
            assert_eq!(wait(second.observe_value()).unwrap(), n.wrapping_mul(3));
        }
    }
}
"#,
    );
}

#[test]
fn authored_pool_work_matches_real_jvm() {
    let Some(result) = support::run(
        &[
            (
                "PoolSample.ys",
                include_str!("fixtures/native_async/PoolSample.ys"),
            ),
            (
                "PoolWork.ys",
                include_str!("fixtures/native_async/PoolWork.ys"),
            ),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            for(int n:new int[]{Integer.MIN_VALUE,-9,0,7,Integer.MAX_VALUE}){
                var first=t.PoolWorkScript.PoolWork.RunValue(n);
                var second=t.PoolWorkScript.PoolWork.Immediate(n);
                if(first.Result()!=(n+1)*2||first.Result()!=(n+1)*2||second.Result()!=n*3||second.Result()!=n*3||t.PoolWorkScript.PoolWork.Detached(n).Result()!=n)return "mismatch";
                var record=t.PoolWorkScript.PoolWork.Record(new t.PoolSampleScript.PoolSample(n,-n));
                for(int i=0;i<2;i++)if(record.Result().X()!=n+1||record.Result().Y()!=-n)return "record";
            }
            var gate=new dev.yog.script.threading.tasks.TaskCompletionSource1<Integer>();
            var pending=t.PoolWorkScript.PoolWork.AfterGate(gate.Task());
            if(pending.IsCompleted())return "gate ignored";
            gate.SetResult(41);
            if(pending.Result()!=42)return "gate result";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const SIGNAL_WORK: &str = include_str!("fixtures/native_async/SignalWork.ys");

#[test]
fn signal_preserves_shared_eager_waits_in_native_lowering() {
    let source = [NativeSource {
        name: "SignalWork.ys",
        text: SIGNAL_WORK,
    }];
    lower_project(&source).unwrap();
    let code = lower_project_with_runtime(&source).unwrap().code;
    assert!(code.contains(".wait_async()"), "{code}");
    assert!(code.contains(".await_set().await?"), "{code}");
    assert!(code.contains(".clone()"), "{code}");
    assert!(!code.contains("DriverPlan::Timers"), "{code}");
    run_native(
        "SignalWork.ys",
        SIGNAL_WORK,
        include_str!("fixtures/native_async/signal-driver.rs.txt"),
    );
}

#[test]
fn signal_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[("SignalWork.ys", SIGNAL_WORK)],
        include_str!("fixtures/native_async/signal-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn signal_refuses_shadowed_contract_and_unchecked_or_mutable_alias() {
    for source in [
        "using System.Threading.Tasks; public sealed class Signal { public Task WaitAsync() => Task.CompletedTask; } public sealed class Use { public static async Task<i32> Read(Signal gate) { await gate.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Signal gate) { let mut alias = gate; await alias.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Signal gate) { let alias = gate; alias = new Signal(); await alias.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Signal gate) { gate.Wait(); return 1; } }",
    ] {
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Use.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
}

const SCALAR_WIDTH_WORK: &str = include_str!("fixtures/native_async/ScalarWidthWork.ys");

#[test]
fn native_narrow_task_channel_and_join_payloads_preserve_exact_widths() {
    run_native(
        "ScalarWidthWork.ys",
        SCALAR_WIDTH_WORK,
        include_str!("fixtures/native_async/scalar-width-driver.rs.txt"),
    );
}

#[test]
fn narrow_task_channel_and_join_payloads_match_real_jvm() {
    let Some(result) = support::run(
        &[("ScalarWidthWork.ys", SCALAR_WIDTH_WORK)],
        include_str!("fixtures/native_async/scalar-width-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

const COUNTDOWN_WORK: &str = include_str!("fixtures/native_async/CountdownWork.ys");

#[test]
fn countdown_preserves_eager_shared_completion_in_native_lowering() {
    let source = [NativeSource {
        name: "CountdownWork.ys",
        text: COUNTDOWN_WORK,
    }];
    let code = lower_project_with_runtime(&source).unwrap().code;
    assert!(code.contains(".wait_async()"), "{code}");
    assert!(code.contains(".await_set().await?"), "{code}");
    assert!(code.contains(".clone()"), "{code}");
    assert!(!code.contains("DriverPlan::Timers"), "{code}");
    run_native(
        "CountdownWork.ys",
        COUNTDOWN_WORK,
        include_str!("fixtures/native_async/countdown-driver.rs.txt"),
    );
}

#[test]
fn countdown_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[("CountdownWork.ys", COUNTDOWN_WORK)],
        include_str!("fixtures/native_async/countdown-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn countdown_refuses_shadowed_contract_and_blocking_or_mutable_handles() {
    for source in [
        "using System.Threading.Tasks; public sealed class Countdown { public Task WaitAsync() => Task.CompletedTask; } public sealed class Use { public static async Task<i32> Read(Countdown gate) { await gate.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Countdown gate) { let mut alias = gate; await alias.WaitAsync(); return 1; } }",
        "using System.Threading; using System.Threading.Tasks; public sealed class Use { public static async Task<i32> Read(Countdown gate) { gate.Wait(); return 1; } }",
    ] {
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Use.ys",
                text: source
            }])
            .is_err(),
            "{source}"
        );
    }
}
