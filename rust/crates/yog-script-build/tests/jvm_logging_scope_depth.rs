//! Scope reporting uses a borrowed, iterative snapshot of the flow's chain.
mod support;

#[test]
fn deeply_nested_logging_scopes_enumerate_without_consuming_the_stack() {
    let Some(result) = support::run(
        &[],
        include_str!("fixtures/logging-scope-depth-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
