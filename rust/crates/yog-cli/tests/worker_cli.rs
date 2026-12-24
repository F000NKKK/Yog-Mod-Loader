use std::process::Command;

fn run(program: &str, args: &[&str]) -> std::process::Output {
    Command::new(program).args(args).output().unwrap()
}

#[test]
fn root_help_lists_only_groups_and_nested_help_lists_group_commands() {
    let root = run(env!("CARGO_BIN_EXE_yog"), &["--help"]);
    assert!(root.status.success());
    let root = String::from_utf8(root.stdout).unwrap();
    for group in ["project", "generate", "compile", "game", "package", "tools"] {
        assert!(root.contains(group));
    }
    assert!(!root.contains("--dev"));
    let nested = run(env!("CARGO_BIN_EXE_yog"), &["generate", "--help"]);
    let direct = run(env!("CARGO_BIN_EXE_yog-generator"), &["--help"]);
    assert!(nested.status.success() && direct.status.success());
    assert_eq!(nested.stdout, direct.stdout);
    let nested = String::from_utf8(nested.stdout).unwrap();
    assert!(nested.contains("workspace") && nested.contains("resources"));
    assert!(!nested.contains("publish"));
    let nested = run(env!("CARGO_BIN_EXE_yog"), &["compile", "--help"]);
    let direct = run(env!("CARGO_BIN_EXE_yog-compiler"), &["--help"]);
    assert!(nested.status.success() && direct.status.success());
    assert_eq!(nested.stdout, direct.stdout);
}

#[test]
fn direct_worker_reports_real_command_failure() {
    let output = run(
        env!("CARGO_BIN_EXE_yog-generator"),
        &["workspace", "--invalid"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage: yog prepare"));
}
