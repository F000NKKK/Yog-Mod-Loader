//! Shared JVM one-time initialization used by DI activations and logging.
mod support;

#[test]
fn once_serializes_all_writers_and_preserves_retry_and_nullable_values() {
    let Some(result) = support::run(
        &[("OnceProbe.ys", include_str!("fixtures/OnceProbe.ys"))],
        include_str!("fixtures/once-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn asynchronous_once_detects_logical_cycles_without_rejecting_independent_callers() {
    let Some(result) = support::run(
        &[(
            "AsyncOnceProbe.ys",
            include_str!("fixtures/AsyncOnceProbe.ys"),
        )],
        include_str!("fixtures/async-once-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn independent_cached_activations_cannot_wait_on_each_other() {
    let Some(result) = support::run(
        &[(
            "AsyncOnceProbe.ys",
            include_str!("fixtures/AsyncOnceProbe.ys"),
        )],
        include_str!("fixtures/async-once-independent-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn single_task_combinators_do_not_hide_activation_cycles() {
    let Some(result) = support::run(
        &[(
            "AsyncOnceProbe.ys",
            include_str!("fixtures/AsyncOnceProbe.ys"),
        )],
        include_str!("fixtures/async-once-forwarded-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn joins_detect_activation_cycles_when_the_independent_companion_succeeds() {
    let Some(result) = support::run(
        &[(
            "AsyncOnceProbe.ys",
            include_str!("fixtures/AsyncOnceProbe.ys"),
        )],
        include_str!("fixtures/async-once-dynamic-join-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
