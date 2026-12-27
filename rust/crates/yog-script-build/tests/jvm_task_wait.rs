//! Blocking observations must not retain waiters or depend on user callbacks.
mod support;

#[test]
fn timed_and_interrupted_waits_release_storage_and_side_waits_pump() {
    let Some(result) = support::run(&[], include_str!("fixtures/task_wait_driver.java.txt")) else {
        return;
    };
    assert_eq!(result, "PASS");
}
