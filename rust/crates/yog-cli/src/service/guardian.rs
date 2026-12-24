//! A tiny job owner whose control pipe is inherited from the worker process.
//! The guardian survives a Unix daemon crash long enough to terminate/reap
//! the actual job tree. No mutating job is automatically replayed.
use std::{io, process::Stdio};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

pub(crate) async fn run(args: &[String]) -> io::Result<i32> {
    let mut control = tokio::io::stdin();
    if control.read_u8().await? != 1 {
        return Err(io::Error::other("invalid guardian launch gate"));
    }
    let exe = std::env::current_exe()?;
    let mut command = Command::new(exe);
    command
        .arg("--job")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut child = yog_worker_channel::process::ManagedChild::spawn(&mut command)?;
    let mut gate = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("job launch gate missing"))?;
    gate.write_all(&[1]).await?;
    drop(gate);
    tokio::select! {
        result = child.wait() => Ok(result?.code().unwrap_or(1)),
        _ = control.read_u8() => {
            // EOF if the daemon died, or an intentional control message.
            child.stop().await?;
            Ok(130)
        }
    }
}
