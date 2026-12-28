//! Fail-fast joins retire every pending observer before notifying the caller.
mod support;

#[test]
fn task_join_releases_pending_observers_on_failure() {
    let Some(result) = support::run(&[], include_str!("fixtures/task_join_driver.java.txt")) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn combinations_keep_guard_when_only_one_actual_dependency_remains() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/task_join_guard_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
