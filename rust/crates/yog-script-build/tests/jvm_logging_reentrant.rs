//! A target cannot wait on the drain that is waiting for that very target.
mod support;

#[test]
fn queued_target_self_wait_fails_instead_of_deadlocking() {
    let Some(result) = support::run(
        &[(
            "LoggingReentrantSink.ys",
            include_str!("fixtures/LoggingReentrantSink.ys"),
        )],
        include_str!("fixtures/logging-reentrant-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
