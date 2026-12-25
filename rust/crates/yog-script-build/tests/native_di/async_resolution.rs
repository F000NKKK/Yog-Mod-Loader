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
    assert!(lower_project(&source).is_err());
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
    ] {
        assert!(
            lower_project_with_runtime(&sources(&source)).is_err(),
            "{source}"
        );
    }
}
