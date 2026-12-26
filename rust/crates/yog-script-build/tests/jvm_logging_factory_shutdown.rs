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
