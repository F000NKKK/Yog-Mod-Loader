//! Real JVM channel admission, close and multiple concurrent endpoints.
mod support;

#[test]
fn channel_admission_close_and_concurrent_endpoints() {
    let Some(result) = support::run(
        &[("ChannelProbe.ys", include_str!("fixtures/ChannelProbe.ys"))],
        include_str!("fixtures/channel-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
