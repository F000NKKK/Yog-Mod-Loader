mod support;

#[test]
fn factory_shutdown_releases_admission_lock_before_provider_callback() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/logging-factory-lock-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn factory_async_shutdown_drains_all_providers_and_shares_terminal_task() {
    let Some(result) = support::run(
        &[
            (
                "LoggingAdmissionSink.ys",
                include_str!("fixtures/LoggingAdmissionSink.ys"),
            ),
            (
                "LoggingFactoryConsumer.ys",
                include_str!("fixtures/LoggingFactoryConsumer.ys"),
            ),
        ],
        include_str!("fixtures/logging-factory-async-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn factory_async_shutdown_drains_a_previously_admitted_preparation() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/logging-factory-preparation-close-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn factory_async_shutdown_drains_only_committed_providers_after_preparation_failure() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/logging-factory-preparation-failure-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn factory_async_shutdown_rejects_nested_cycles_and_drains_later_providers() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/logging-factory-preparation-cycle-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
