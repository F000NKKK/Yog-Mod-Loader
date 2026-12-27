//! A completed WhenAny must release its losing observers before notification.
mod support;

#[test]
fn task_races_retire_losers_on_every_completion_path() {
    let Some(result) = support::run(&[], include_str!("fixtures/task_race_driver.java.txt")) else {
        return;
    };
    assert_eq!(result, "PASS");
}
