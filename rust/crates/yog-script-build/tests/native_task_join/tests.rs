use super::{NativeSource, lower_project, lower_project_with_runtime, run_native, support};

const SOURCE: &str = include_str!("../fixtures/native_async/JoinWork.ys");

#[test]
fn authored_when_all_lowers_to_shared_runtime() {
    let source = NativeSource {
        name: "JoinWork.ys",
        text: SOURCE,
    };
    assert!(lower_project(&[source]).is_err());
    let code = lower_project_with_runtime(&[source]).unwrap().code;
    assert!(code.contains("Task::when_all_void(&["));
    assert!(code.contains("Task<()>"));
    assert!(code.contains("DriverPlan::Compute"));
    run_native(
        "JoinWork.ys",
        SOURCE,
        include_str!("../fixtures/native_async/join-driver.rs.txt"),
    );
}

#[test]
fn authored_when_all_and_generic_jvm_contract() {
    let Some(result) = support::run(
        &[("JoinWork.ys", SOURCE)],
        include_str!("../fixtures/native_async/join-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
