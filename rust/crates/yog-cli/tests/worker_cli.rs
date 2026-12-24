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
fn coordinator_propagates_real_worker_failures() {
    let nested = run(
        env!("CARGO_BIN_EXE_yog"),
        &["generate", "workspace", "--invalid"],
    );
    let direct = run(
        env!("CARGO_BIN_EXE_yog-generator"),
        &["workspace", "--invalid"],
    );
    assert!(!nested.status.success() && !direct.status.success());
    assert_eq!(nested.status.code(), direct.status.code());
    assert_eq!(nested.stderr, direct.stderr);
    assert!(String::from_utf8_lossy(&nested.stderr).contains("usage: yog prepare"));
}

#[cfg(unix)]
#[test]
fn cancellation_stops_worker_and_descendant_processes() {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        thread,
        time::{Duration, Instant},
    };
    let dir = std::env::temp_dir().join(format!("yog-worker-cancel-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let coordinator = dir.join("yog");
    fs::copy(env!("CARGO_BIN_EXE_yog"), &coordinator).unwrap();
    let worker = dir.join("yog-generator");
    fs::write(
        &worker,
        "#!/bin/sh\n(sleep 2; touch survived) &\ntouch started\nwait\n",
    )
    .unwrap();
    fs::set_permissions(&worker, fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = Command::new(&coordinator)
        .current_dir(&dir)
        .args(["generate", "workspace"])
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !dir.join("started").exists() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "worker never started"
        );
        thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: this is our own currently running coordinator child.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    assert_eq!(child.wait().unwrap().code(), Some(130));
    thread::sleep(Duration::from_millis(2100));
    assert!(!dir.join("survived").exists());
    fs::remove_dir_all(dir).unwrap();
}
