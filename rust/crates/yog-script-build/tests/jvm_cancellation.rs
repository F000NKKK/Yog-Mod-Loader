//! Real JVM cancellation registration, linked lifetime, deadlines and races.
mod support;

const SOURCES: &[(&str, &str)] = &[(
    "CancellationProbe.ys",
    include_str!("fixtures/CancellationProbe.ys"),
)];

#[test]
fn authored_source_observes_linked_cancellation_and_late_registration() {
    let Some(result) = support::run(SOURCES, "t.CancellationProbeScript.CancellationProbe.Run()")
    else {
        return;
    };
    assert_eq!(result, "true");
}

#[test]
fn concurrent_cancel_and_registration_select_each_callback_once() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/cancellation_races.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn linked_cleanup_and_deadlines_use_the_existing_timer_pool() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/cancellation_deadlines.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn cancelled_task_is_terminal_and_is_not_reported_as_success_or_fault() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/task_cancelled_status.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn cancellable_delays_keep_the_side_clock_and_detach_cancelled_entries() {
    let Some(result) = support::run(
        SOURCES,
        include_str!("fixtures/cancellable_delay_side.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
