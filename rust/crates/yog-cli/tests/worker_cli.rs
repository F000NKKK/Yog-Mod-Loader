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
    let direct = String::from_utf8(direct.stdout).unwrap();
    assert!(direct.starts_with("Usage: yog-generator <command>"));
    assert!(direct.contains("workspace") && direct.contains("resources"));
    let nested = String::from_utf8(nested.stdout).unwrap();
    assert!(nested.starts_with("Usage: yog generate <command>"));
    assert!(nested.contains("workspace") && nested.contains("resources"));
    assert!(!nested.contains("publish"));
    let nested = run(env!("CARGO_BIN_EXE_yog"), &["compile", "--help"]);
    let direct = run(env!("CARGO_BIN_EXE_yog-compiler"), &["--help"]);
    assert!(nested.status.success() && direct.status.success());
    assert!(
        String::from_utf8(nested.stdout)
            .unwrap()
            .starts_with("Usage: yog compile <command>")
    );
    assert!(
        String::from_utf8(direct.stdout)
            .unwrap()
            .starts_with("Usage: yog-compiler <command>")
    );
    let nested = run(env!("CARGO_BIN_EXE_yog"), &["compile", "native", "--help"]);
    let direct = run(env!("CARGO_BIN_EXE_yog-compiler"), &["native", "--help"]);
    assert!(nested.status.success() && direct.status.success());
    assert!(
        String::from_utf8(nested.stdout)
            .unwrap()
            .starts_with("Usage: yog compile native")
    );
    assert!(
        String::from_utf8(direct.stdout)
            .unwrap()
            .starts_with("Usage: yog-compiler native")
    );
}

#[test]
fn installed_workers_expose_their_own_version_without_a_project_or_daemon() {
    for (name, program) in [
        ("yog-generator", env!("CARGO_BIN_EXE_yog-generator")),
        ("yog-compiler", env!("CARGO_BIN_EXE_yog-compiler")),
    ] {
        for flag in ["--version", "-V"] {
            let result = run(program, &[flag]);
            assert!(result.status.success());
            assert_eq!(
                String::from_utf8(result.stdout).unwrap().trim(),
                format!("{name} {}", env!("CARGO_PKG_VERSION"))
            );
            assert!(result.stderr.is_empty());
        }
    }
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
