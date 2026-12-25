//! Scope transfer and disposal through the real compiled logging API.
mod support;

const SOURCES: &[(&str, &str)] = &[
    (
        "ScopeResourceHolder.ys",
        include_str!("fixtures/ScopeResourceHolder.ys"),
    ),
    (
        "ScopeOwnershipProbe.ys",
        include_str!("fixtures/ScopeOwnershipProbe.ys"),
    ),
    (
        "ScopeTransferProbe.ys",
        include_str!("fixtures/ScopeTransferProbe.ys"),
    ),
    (
        "ScopeProbeLogger.ys",
        include_str!("fixtures/ScopeProbeLogger.ys"),
    ),
    (
        "ScopeProbeProvider.ys",
        include_str!("fixtures/ScopeProbeProvider.ys"),
    ),
];

#[test]
fn aggregate_scope_keeps_providers_alive_until_disposal() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/logging-scope-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn conditional_disposable_transfers_only_disarm_the_executed_path() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/logging-scope-transfer-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn aggregate_scope_drains_all_resources_and_preserves_acquisition_failure() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/logging-scope-fault-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
