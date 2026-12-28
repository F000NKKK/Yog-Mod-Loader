//! Real JVM queued logging batch barriers and concurrent admission.
mod support;

const SOURCES: &[(&str, &str)] = &[("BatchSink.ys", include_str!("fixtures/BatchSink.ys"))];

#[test]
fn batches_preserve_order_and_complete_flush_before_later_io() {
    let Some(result) = support::run(SOURCES, include_str!("fixtures/log_batch_order.java.txt"))
    else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn batched_writes_count_in_flight_capacity_and_propagate_failure() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/log_batch_capacity.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn failure_of_a_batch_that_consumed_a_flush_barrier_reaches_all_waiters() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/log_batch_barrier_failure.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn failure_of_a_flush_observer_cannot_fault_the_draining_provider() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/log_batch_observer_failure.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
