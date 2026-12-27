use super::{NativeSource, lower_project, lower_project_with_runtime, run_native, support};

const SOURCE: &str = include_str!("../fixtures/native_async/JoinWork.ys");

#[test]
fn authored_when_all_lowers_to_shared_runtime() {
    let source = NativeSource {
        name: "JoinWork.ys",
        text: SOURCE,
    };
    assert!(lower_project(&[source]).is_ok());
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

const GENERIC: &str = include_str!("../fixtures/native_async/GenericJoinWork.ys");

#[test]
fn authored_scalar_combinations_use_dense_results_and_original_winners() {
    let source = NativeSource {
        name: "GenericJoinWork.ys",
        text: GENERIC,
    };
    assert!(lower_project(&[source]).is_ok());
    let code = lower_project_with_runtime(&[source])
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("Task::<i32>::when_all_values"));
    assert!(code.contains("Task::<i32>::when_any"));
    assert!(code.contains("Task::from_result(::std::vec::Vec::<i32>::from"));
    assert!(code.contains(".get("));
    assert!(code.contains("v_joined.observe_completion().await?;"));
    assert!(code.contains("let v_alias = v_joined.clone();"));
    assert!(code.contains("let v_same = v_alias.clone();"));
    run_native(
        "GenericJoinWork.ys",
        GENERIC,
        include_str!("../fixtures/native_async/generic-join-driver.rs.txt"),
    );
}

#[test]
fn authored_scalar_combinations_match_real_jvm() {
    let Some(result) = support::run(
        &[("GenericJoinWork.ys", GENERIC)],
        include_str!("../fixtures/native_async/generic-join-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn joined_array_cannot_escape_or_be_mutated_in_native_subset() {
    for body in [
        "let values = await Task.WhenAll(Task.FromResult(1)); values[0] = 2; return values[0];",
        "let values = await Task.WhenAll(Task.FromResult(1)); let alias = values; return alias[0];",
        "let task = Task.WhenAll(Task.FromResult(1)); let alias = task; let values = await alias; return values[0];",
        "let task = Task.WhenAny(Task.FromResult(1)); let mut alias = task; let winner = await alias; return await winner;",
        "let task = Task.WhenAny(Task.FromResult(1)); let alias = task; alias = Task.WhenAny(Task.FromResult(2)); let winner = await alias; return await winner;",
    ] {
        let source = format!(
            "using System.Threading.Tasks; public sealed class Unsupported {{ public static async Task<i32> Run() {{ {body} }} }}"
        );
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Unsupported.ys",
                text: &source
            }])
            .is_err(),
            "{source}"
        );
    }
}
