//! Runtime reference behavior for native reset-event admission.
mod support;

#[test]
fn reset_events_share_eager_fifo_or_broadcast_admission() {
    let Some(result) = support::run(&[], include_str!("fixtures/signal_driver.java.txt")) else {
        return;
    };
    assert_eq!(result, "PASS");
}
