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
