//! A client session may run, cancel and repeat jobs without restarting the
//! worker daemon. The command set is restricted to that worker's own role.
use std::{io, process::Stdio, sync::Arc};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    process::Command,
    sync::{Semaphore, mpsc},
};

use super::protocol::{self, Event, Operation, Request, VERSION};
use crate::frontend::{Role, arguments, stop_worker, worker_group, worker_name};

pub(super) async fn serve<S>(
    role: Role,
    build: &'static str,
    stream: S,
    lease: Arc<Semaphore>,
) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let (mut reader, mut writer) = tokio::io::split(stream);
    // Reading is independent of output. We never cancel a partially read frame.
    let (tx, mut requests) = mpsc::channel(8);
    let read = tokio::spawn(async move {
        while let Ok(request) = protocol::read::<_, Request>(&mut reader).await {
            if tx.send(request).await.is_err() {
                break;
            }
        }
    });
    let outcome = async {
        while let Some(request) = requests.recv().await {
            if request.version != VERSION {
                protocol::write(
                    &mut writer,
                    &Event::Error {
                        detail: "incompatible worker protocol version".into(),
                    },
                )
                .await?;
                break;
            }
            match request.operation {
                Operation::Ping => {
                    protocol::write(
                        &mut writer,
                        &Event::Ready {
                            version: VERSION,
                            service: worker_name(role),
                            build,
                        },
                    )
                    .await?
                }
                Operation::Cancel { .. } => {
                    protocol::write(
                        &mut writer,
                        &Event::Error {
                            detail: "no active job in this session".into(),
                        },
                    )
                    .await?
                }
                Operation::Run {
                    id,
                    cwd,
                    args,
                    environment,
                } => {
                    // Bound concurrent processes; the actual job owns a
                    // shared project lease across both daemon types.
                    let Ok(_permit) = lease.clone().try_acquire_owned() else {
                        protocol::write(
                            &mut writer,
                            &Event::Error {
                                detail: "worker busy".into(),
                            },
                        )
                        .await?;
                        continue;
                    };
                    let result = launch(role, &cwd, &args, &environment).await;
                    match result {
                        Ok(mut child) => {
                            let outcome = relay(id, &mut child, &mut requests, &mut writer).await;
                            if outcome.is_err() {
                                #[cfg(unix)]
                                {
                                    child.stdin.take();
                                    if tokio::time::timeout(
                                        std::time::Duration::from_secs(3),
                                        child.wait(),
                                    )
                                    .await
                                    .is_err()
                                    {
                                        let _ = stop_worker(&mut child).await;
                                    }
                                }
                                #[cfg(windows)]
                                let _ = stop_worker(&mut child).await;
                                return outcome;
                            }
                        }
                        Err(detail) => {
                            protocol::write(&mut writer, &Event::Error { detail }).await?
                        }
                    }
                }
            }
        }
        Ok(())
    }
    .await;
    read.abort();
    outcome
}

async fn launch(
    role: Role,
    cwd: &std::path::Path,
    args: &[String],
    environment: &super::environment::JobEnvironment,
) -> Result<yog_worker_channel::process::ManagedChild, String> {
    arguments(worker_group(role), args)?;
    if !cwd.is_absolute() || !cwd.is_dir() {
        return Err("worker needs an existing absolute working directory".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    // Unix needs a guardian to observe owner-pipe EOF and terminate the
    // process group. Windows Job Objects already terminate the entire tree
    // when the worker dies; use one gated child rather than a nested guardian.
    #[cfg(unix)]
    cmd.arg("--guard");
    #[cfg(windows)]
    cmd.arg("--job");
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    environment.apply(&mut cmd);
    let mut child =
        yog_worker_channel::process::ManagedChild::spawn(&mut cmd).map_err(|e| e.to_string())?;
    let gate = child.stdin.as_mut().ok_or("worker launch gate missing")?;
    gate.write_all(&[1]).await.map_err(|e| e.to_string())?;
    gate.flush().await.map_err(|e| e.to_string())?;
    #[cfg(windows)]
    drop(child.stdin.take());
    Ok(child)
}

async fn relay<W: AsyncWrite + Unpin>(
    id: u64,
    child: &mut yog_worker_channel::process::ManagedChild,
    requests: &mut mpsc::Receiver<Request>,
    writer: &mut W,
) -> io::Result<()> {
    // Child::wait closes its own stdin. Keep the guardian's control pipe
    // separate or merely polling wait would cancel a live job.
    #[cfg(unix)]
    let mut control = child.stdin.take();
    protocol::write(writer, &Event::Started { id }).await?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("worker stdout missing"))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("worker stderr missing"))?;
    let mut out = [0; 8192];
    let mut err = [0; 8192];
    let (mut out_closed, mut err_closed, mut code) = (false, false, None);
    loop {
        if let Some(code) = code
            && out_closed
            && err_closed
        {
            return protocol::write(writer, &Event::Finished { id, code }).await;
        }
        tokio::select! {
            result = child.wait(), if code.is_none() => {
                code = Some(result?.code().unwrap_or(1));
                // A remaining descendant may still own an inherited output
                // pipe after the job entrypoint exited. Close its containment
                // before waiting for EOF.
                #[cfg(windows)]
                child.stop().await?;
            }
            result = stdout.read(&mut out), if !out_closed => {
                let n = result?;
                out_closed = n == 0;
                if n != 0 { protocol::write(writer, &Event::Output { id, stream: "stdout", bytes: &out[..n] }).await?; }
            }
            result = stderr.read(&mut err), if !err_closed => {
                let n = result?;
                err_closed = n == 0;
                if n != 0 { protocol::write(writer, &Event::Output { id, stream: "stderr", bytes: &err[..n] }).await?; }
            }
            req = requests.recv() => {
                match req {
                    Some(Request { version: VERSION, operation: Operation::Cancel { id: target } }) if target == id => {
                        #[cfg(unix)]
                        {
                            control.take();
                            if code.is_some() { code = Some(130); }
                        }
                        #[cfg(windows)]
                        {
                            stop_worker(child).await?;
                            code = Some(130);
                        }
                    }
                    Some(Request { version: VERSION, operation: Operation::Ping }) => {
                        protocol::write(writer, &Event::Error { detail: "job running".into() }).await?;
                    }
                    Some(_) => protocol::write(writer, &Event::Error { detail: "request does not match the active job".into() }).await?,
                    None => return Err(io::Error::new(io::ErrorKind::BrokenPipe, "worker client disconnected")),
                }
            }
        }
    }
}
