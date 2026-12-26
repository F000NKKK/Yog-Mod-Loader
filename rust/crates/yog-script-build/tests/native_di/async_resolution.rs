use super::{
    CLOCK, NativeProbe, NativeSource, PRIMARY, SETTINGS, lower_project, lower_project_with_runtime,
    support,
};

const ADAPTER: &str = include_str!("../fixtures/native_di/AsyncHostServices.ys");

fn sources(adapter: &str) -> Vec<NativeSource<'_>> {
    vec![
        NativeSource {
            name: "Clock.ys",
            text: CLOCK,
        },
        NativeSource {
            name: "Primary.ys",
            text: PRIMARY,
        },
        NativeSource {
            name: "Settings.ys",
            text: SETTINGS,
        },
        NativeSource {
            name: "AsyncHostServices.ys",
            text: adapter,
        },
    ]
}

#[test]
fn asynchronous_scope_lease_keeps_the_existing_graph_and_shared_identity() {
    let source = sources(ADAPTER);
    assert!(lower_project(&source).is_ok());
    let code = lower_project_with_runtime(&source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("::yog_di::Arc<::yog_di::Scope>"), "{code}");
    assert!(code.contains("Task::start_shared(async move"), "{code}");
    assert!(
        code.contains("resolve_keyed_async::<YsClock, YsPrimary>()"),
        "{code}"
    );
    assert!(code.contains("Task<YsClock>"), "{code}");
    assert!(!code.contains("Task<::yog_di::Arc"), "{code}");
    assert!(
        code.contains("Task<Option<::yog_di::Arc<YsClock>>>"),
        "{code}"
    );
    assert!(
        code.contains("try_resolve_keyed_async::<YsClock, YsPrimary>()"),
        "{code}"
    );
    assert!(code.contains("try_resolve_async::<YsClock>()"), "{code}");
    assert!(
        code.contains(".as_ref().expect(\"checked non-null Shared\")"),
        "{code}"
    );
    assert!(code.contains("if (v_clock).is_none()"), "{code}");
    let probe = NativeProbe::new(
        &code,
        include_str!("../fixtures/native_di/async-driver.rs.txt"),
        "async-resolution",
    );
    for flags in [&[][..], &["--release"][..]] {
        assert_eq!(probe.run(flags).trim(), "PASS");
    }
}

#[test]
fn asynchronous_scope_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[
            ("Clock.ys", CLOCK),
            ("Primary.ys", PRIMARY),
            ("Settings.ys", SETTINGS),
            ("AsyncHostServices.ys", ADAPTER),
        ],
        include_str!("../fixtures/native_di/async-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn asynchronous_scope_rejects_borrowed_or_unchecked_resolution() {
    for source in [
        ADAPTER.replace("Shared<Scope> scope", "in Shared<Scope> scope"),
        ADAPTER
            .replace("Shared<Scope> scope", "in Scope scope")
            .replace("scope.Value.", "scope."),
        ADAPTER.replace(
            "await scope.Value.ResolveAsync<Clock>()",
            "await Task.FromResult(scope.Value.Resolve<Clock>())",
        ),
        ADAPTER.replace("public static async", "public readonly async"),
        ADAPTER.replace(
            "=> await scope.Value.TryResolveAsync<Clock>();",
            "=> await Task.FromResult(scope.Value.TryResolve<Clock>());",
        ),
        ADAPTER.replace(
            "Task<Shared<Clock>?> OptionalClock",
            "Task<Shared<Clock>> OptionalClock",
        ),
        ADAPTER.replace(
            "Task<Shared<Clock>?> OptionalClock",
            "Task<Shared<Settings>?> OptionalClock",
        ),
    ] {
        assert!(
            lower_project_with_runtime(&sources(&source)).is_err(),
            "{source}"
        );
    }
}

#[test]
fn scalar_scope_rejects_mutable_aliases_and_unchecked_control_flow() {
    for source in [
        ADAPTER.replace("let clock = await", "let mut clock = await"),
        ADAPTER.replace(
            "let count: Shared<i32> = await scope.Value.ResolveAsync<i32>();",
            "let count = clock;",
        ),
        ADAPTER.replace(
            "return clock.Value.Ticks + count.Value + keyed.Value.Ticks;",
            "if (count.Value > 0) { return clock.Value.Ticks; } return keyed.Value.Ticks;",
        ),
        ADAPTER.replace(
            "let clock = await scope.Value.TryResolveAsync<Clock>();",
            "let mut clock = await scope.Value.TryResolveAsync<Clock>();",
        ),
        ADAPTER.replace(
            "if (clock == null) { return -1; }",
            "if (clock == null) { return -1; } else { return 1; }",
        ),
        ADAPTER.replace(
            "let count: Shared<i32>? = await scope.Value.TryResolveAsync<i32>();",
            "let count = clock;",
        ),
        ADAPTER.replace(
            "let keyed = await scope.Value.ResolveKeyedAsync<Clock, Primary>();",
            "let keyed = await Task.FromResult(scope.Value.ResolveKeyed<Clock, Primary>());",
        ),
    ] {
        assert!(
            lower_project_with_runtime(&sources(&source)).is_err(),
            "{source}"
        );
    }
}
