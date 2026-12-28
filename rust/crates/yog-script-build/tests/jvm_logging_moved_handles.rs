//! Terminal wait guards follow the observation, not the creation, context.
mod support;

#[test]
fn moved_logger_handles_and_transparent_task_wrappers_keep_real_completion() {
    let Some(result) = support::run(
        &[(
            "LoggingMovedSink.ys",
            include_str!("fixtures/LoggingMovedSink.ys"),
        )],
        include_str!("fixtures/logging-moved-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
