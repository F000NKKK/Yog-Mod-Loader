//! Host errors from task delegates must settle the corresponding task.
mod support;

#[test]
fn task_delegate_host_errors_are_terminal() {
    let Some(result) = support::run(&[], include_str!("fixtures/task-faults-driver.java.txt"))
    else {
        return;
    };
    assert_eq!(result, "PASS");
}
