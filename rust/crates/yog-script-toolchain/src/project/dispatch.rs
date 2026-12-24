//! SDK launcher: invoke the exact receipt, preserving the original operation.
use std::{path::PathBuf, process::Stdio, time::Duration};

use crate::{frontend::Role, project::sdk};

pub(crate) async fn dispatch(build: &str, args: &[String]) -> Result<Option<i32>, String> {
    let Some(selection) = sdk::selected()? else {
        return Ok(None);
    };
    let expected = selection.component(sdk::component(Role::Coordinator))?;
    let program = if expected.path.is_file() {
        expected.path.clone()
    } else {
        expected
            .path
            .join("bin")
            .join(format!("yog{}", std::env::consts::EXE_SUFFIX))
    };
    let program = program.canonicalize().map_err(|e| {
        format!(
            "SDK {}: CLI {} unavailable: {e}; repair its installation",
            selection.version(),
            program.display()
        )
    })?;
    let current = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|e| e.to_string())?;
    if current == program {
        if expected.version != build {
            return Err(format!(
                "SDK {} requires {} {}, found {build}; repair its installation",
                selection.version(),
                expected.id,
                expected.version
            ));
        }
        // This is the selected installation. Let its own protocol and Rust
        // ABI validation run, rather than consulting the launcher's version.
        return Ok(None);
    }
    verify(&program, &expected.version).await.map_err(|error| {
        format!(
            "SDK {} requires {} {}: {error}",
            selection.version(),
            expected.id,
            expected.version
        )
    })?;
    execute(program, args).await.map(Some)
}

async fn verify(program: &PathBuf, expected: &str) -> Result<(), String> {
    let mut command = tokio::process::Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(5), command.output())
        .await
        .map_err(|_| "selected CLI identity probe timed out".to_string())?
        .map_err(|e| format!("selected CLI failed to launch: {e}"))?;
    if !output.status.success()
        || String::from_utf8_lossy(&output.stdout).trim() != format!("yog {expected}")
    {
        return Err(
            "selected CLI does not report its receipt version; repair its installation".into(),
        );
    }
    Ok(())
}

#[cfg(unix)]
async fn execute(program: PathBuf, args: &[String]) -> Result<i32, String> {
    use std::os::unix::process::CommandExt;
    // Replace the caller instead of leaving a forwarding process. Its terminal,
    // PID, signals and exit status continue to belong to the selected CLI.
    let error = std::process::Command::new(program).args(args).exec();
    Err(format!("selected SDK CLI launch failed: {error}"))
}

#[cfg(windows)]
async fn execute(program: PathBuf, args: &[String]) -> Result<i32, String> {
    // The delegate shares the caller's console and standard handles. It owns
    // its supervised service lifecycle, so it must not be in a kill-on-close
    // job around this forwarding process.
    let status = tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .status()
        .await
        .map_err(|e| format!("selected SDK CLI launch failed: {e}"))?;
    Ok(status.code().unwrap_or(1))
}
