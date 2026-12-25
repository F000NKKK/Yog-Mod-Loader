mod support;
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
    let direct = run(support::worker("yog-script-generator"), &["--help"]);
    assert!(nested.status.success() && direct.status.success());
    let direct = String::from_utf8(direct.stdout).unwrap();
    assert!(direct.starts_with("Usage: yog-script-generator <command>"));
    assert!(direct.contains("workspace") && direct.contains("resources"));
    let nested = String::from_utf8(nested.stdout).unwrap();
    assert!(nested.starts_with("Usage: yog generate <command>"));
    assert!(nested.contains("workspace") && nested.contains("resources"));
    assert!(!nested.contains("publish"));
    let nested = run(env!("CARGO_BIN_EXE_yog"), &["compile", "--help"]);
    let direct = run(support::worker("yog-script-compiler"), &["--help"]);
    assert!(nested.status.success() && direct.status.success());
    assert!(
        String::from_utf8(nested.stdout)
            .unwrap()
            .starts_with("Usage: yog compile <command>")
    );
    assert!(
        String::from_utf8(direct.stdout)
            .unwrap()
            .starts_with("Usage: yog-script-compiler <command>")
    );
    let nested = run(env!("CARGO_BIN_EXE_yog"), &["compile", "native", "--help"]);
    let direct = run(
        support::worker("yog-script-compiler"),
        &["native", "--help"],
    );
    assert!(nested.status.success() && direct.status.success());
    assert!(
        String::from_utf8(nested.stdout)
            .unwrap()
            .starts_with("Usage: yog compile native")
    );
    assert!(
        String::from_utf8(direct.stdout)
            .unwrap()
            .starts_with("Usage: yog-script-compiler native")
    );
}

#[test]
fn installed_workers_expose_their_own_version_without_a_project_or_daemon() {
    for (name, program) in [
        (
            "yog-script-generator",
            support::worker("yog-script-generator"),
        ),
        (
            "yog-script-compiler",
            support::worker("yog-script-compiler"),
        ),
    ] {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(name)
            .join("Cargo.toml");
        if manifest.is_file() {
            let source = std::fs::read_to_string(manifest).unwrap();
            let declared = source
                .lines()
                .find_map(|line| {
                    line.strip_prefix("version = \"")
                        .and_then(|line| line.strip_suffix('"'))
                })
                .expect("independent worker package version");
            assert_eq!(support::worker_version(name), declared);
        }
        for flag in ["--version", "-V"] {
            let result = run(program, &[flag]);
            assert!(result.status.success());
            assert_eq!(
                String::from_utf8(result.stdout).unwrap().trim(),
                format!("{name} {}", support::worker_version(name))
            );
            assert!(result.stderr.is_empty());
        }
    }
}

#[test]
fn direct_worker_reports_real_command_failure() {
    let output = run(
        support::worker("yog-script-generator"),
        &["workspace", "--invalid"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage: yog prepare"));
}
