//! An empty captured execution context is still an isolation boundary.
mod support;

#[test]
fn task_callbacks_isolate_empty_and_nonempty_execution_contexts() {
    let Some(result) = support::run(&[], include_str!("fixtures/task_context_driver.java.txt"))
    else {
        return;
    };
    assert_eq!(result, "PASS");
}
