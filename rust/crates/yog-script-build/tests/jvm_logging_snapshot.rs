//! Concurrent publication and defensive snapshots of the real System.Logging
//! provider fan-out, using authored YS providers on the JVM.
mod support;

#[test]
fn aggregate_logger_publishes_all_providers_without_exposing_its_snapshot() {
    let Some(result) = support::run(
        &[
            (
                "SnapshotLogger.ys",
                include_str!("fixtures/SnapshotLogger.ys"),
            ),
            (
                "SnapshotProvider.ys",
                include_str!("fixtures/SnapshotProvider.ys"),
            ),
        ],
        include_str!("fixtures/logging-snapshot-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn failed_late_provider_initialization_does_not_partially_publish() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/logging-provider-transaction-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn provider_initialization_cannot_reenter_factory_mutation() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/logging-provider-reentry-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
