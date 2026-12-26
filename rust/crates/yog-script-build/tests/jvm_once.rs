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
