//! Root-container ownership and ordered asynchronous shutdown on a real JVM.
mod support;

const SOURCES: &[(&str, &str)] = &[
    (
        "AsyncDependencyInjection.ys",
        include_str!("fixtures/AsyncDependencyInjection.ys"),
    ),
    ("RootCleanup.ys", include_str!("fixtures/RootCleanup.ys")),
];

#[test]
fn singleton_cleanup_requires_closed_scopes_and_drains_in_graph_order() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/root_cleanup_order.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn failed_child_disposal_releases_root_and_failed_singleton_disposal_is_repeatable() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/root_cleanup_failure.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn root_close_and_scope_admission_are_one_atomic_lifetime_transition() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/root_cleanup_admission.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn synchronous_self_disposal_reenters_without_waiting_on_its_own_callback() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/root_cleanup_reentrant.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn asynchronous_self_disposal_reenters_without_releasing_independent_waiters() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/disposal_async_reentrant.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn asynchronous_disposer_cannot_wait_on_moved_own_terminal_or_its_derivatives() {
    let Some(result) = support::run(
        &[(
            "DisposalMovedProbe.ys",
            include_str!("fixtures/DisposalMovedProbe.ys"),
        )],
        include_str!("fixtures/disposal_moved_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
