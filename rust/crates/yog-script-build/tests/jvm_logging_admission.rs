mod support;

#[test]
fn queued_jvm_logger_reserves_before_formatting_and_releases_unpublished_entry() {
    let Some(result) = support::run(
        &[(
            "LoggingAdmissionSink.ys",
            include_str!("fixtures/LoggingAdmissionSink.ys"),
        )],
        include_str!("fixtures/logging-admission-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn queued_logger_settles_flush_and_disposal_without_pumping_caller_context() {
    let Some(result) = support::run(
        &[(
            "LoggingAdmissionSink.ys",
            include_str!("fixtures/LoggingAdmissionSink.ys"),
        )],
        include_str!("fixtures/logging-context-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
