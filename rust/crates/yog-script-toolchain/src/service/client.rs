//! CLI side of the daemon protocol. Output bytes are forwarded verbatim, not
//! parsed as diagnostics or mixed with supervisor status messages.
use super::protocol::{self, VERSION};
use crate::frontend::{Role, cancellation, worker_name};
use serde_json::{Value, json};
use std::io;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

pub(crate) async fn execute(role: Role, endpoint: &str, args: &[String]) -> Result<i32, String> {
    execute_with_output(role, endpoint, args, tokio::io::stdout()).await
}

/// Forward job output to an explicitly chosen writer. LSP preparation uses
/// stderr, so no worker text is ever interleaved with LSP stdout frames.
pub(super) async fn execute_with_output<W: AsyncWrite + Unpin>(
    role: Role,
    endpoint: &str,
    args: &[String],
    output: W,
) -> Result<i32, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let worker = super::component::InstalledWorker::resolve(role, &exe)?;
    let stream = yog_worker_channel::connect(endpoint)
        .await
        .map_err(|e| format!("{endpoint}: {e}"))?;
    run(role, stream, args, worker.version.as_deref(), output)
        .await
        .map_err(|e| e.to_string())
}

async fn run<S, W>(
    role: Role,
    stream: S,
    args: &[String],
    expected_version: Option<&str>,
    mut stdout: W,
) -> io::Result<i32>
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    W: AsyncWrite + Unpin,
{
    let (mut reader, mut writer) = tokio::io::split(stream);
    protocol::write(&mut writer, &json!({"version":VERSION,"op":"ping"})).await?;
    let ready: Value = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        protocol::read(&mut reader),
    )
    .await
    .map_err(|_| io::Error::other("worker handshake timeout"))??;
    if ready["event"] != "ready"
        || ready["version"] != VERSION
        || ready["service"] != worker_name(role)
        || expected_version.is_some_and(|version| ready["build"] != version)
        || ready["build"].as_str().is_none_or(str::is_empty)
    {
        return Err(io::Error::other(
            "worker handshake mismatch: incompatible role or build",
        ));
    }
    let id = 1u64; // request IDs are scoped to this authenticated connection.
    let cwd = std::env::current_dir()?;
    let environment = super::environment::JobEnvironment::capture()?;
    protocol::write(
        &mut writer,
        &json!({"version":VERSION,"op":"run","id":id,"cwd":cwd,"args":args,"environment":environment}),
    )
    .await?;
    let (send, mut events) = tokio::sync::mpsc::channel(16);
    let read = tokio::spawn(async move {
        loop {
            let frame = protocol::read::<_, Value>(&mut reader).await;
            let done = frame.is_err();
            if send.send(frame).await.is_err() || done {
                break;
            }
        }
    });
    let signal = cancellation();
    tokio::pin!(signal);
    let mut cancelled = false;
    let mut stderr = tokio::io::stderr();
    let result = async {
        loop {
            tokio::select! {
                signal = &mut signal, if !cancelled => {
                    signal?;
                    cancelled = true;
                    protocol::write(&mut writer, &json!({"version":VERSION,"op":"cancel","id":id})).await?;
                }
                event = events.recv() => {
                    let event = event.ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "worker disconnected before job completion; the job was not retried"))??;
                    match event["event"].as_str() {
                        Some("started") if event["id"] == id => {}
                        Some("output") if event["id"] == id => {
                            let data: Vec<u8> = serde_json::from_value(event["bytes"].clone()).map_err(io::Error::other)?;
                            match event["stream"].as_str() {
                                Some("stdout") => {stdout.write_all(&data).await?; stdout.flush().await?;}
                                Some("stderr") => {stderr.write_all(&data).await?; stderr.flush().await?;}
                                _ => return Err(io::Error::other("invalid worker output stream")),
                            }
                        }
                        Some("finished") if event["id"] == id => {
                            return event["code"].as_i64().and_then(|code| i32::try_from(code).ok()).ok_or_else(|| io::Error::other("invalid worker exit code"));
                        }
                        Some("error") => return Err(io::Error::other(event["detail"].as_str().unwrap_or("worker error").to_owned())),
                        _ => return Err(io::Error::other("invalid worker event")),
                    }
                }
            }
        }
    }.await;
    read.abort();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::protocol::{Event, Operation, Request};

    #[tokio::test]
    async fn job_stdout_is_forwarded_to_selected_writer() {
        let (client, mut worker) = tokio::io::duplex(8192);
        let role = Role::Generator;
        let server = async {
            let ping: Request = protocol::read(&mut worker).await.unwrap();
            assert!(matches!(ping.operation, Operation::Ping));
            protocol::write(
                &mut worker,
                &Event::Ready {
                    version: VERSION,
                    service: worker_name(role),
                    build: "test",
                },
            )
            .await
            .unwrap();
            let request: Request = protocol::read(&mut worker).await.unwrap();
            let Operation::Run { id, args, .. } = request.operation else {
                panic!("expected generator job");
            };
            assert_eq!(args, ["ui", "--editor"]);
            for bytes in [b"prepared ".as_slice(), b"binding\n".as_slice()] {
                protocol::write(
                    &mut worker,
                    &Event::Output {
                        id,
                        stream: "stdout",
                        bytes,
                    },
                )
                .await
                .unwrap();
            }
            protocol::write(&mut worker, &Event::Finished { id, code: 0 })
                .await
                .unwrap();
        };
        let args = ["ui".to_string(), "--editor".to_string()];
        let mut captured = Vec::new();
        let (status, ()) = tokio::join!(
            run(role, client, &args, Some("test"), &mut captured),
            server
        );
        assert_eq!(status.unwrap(), 0);
        assert_eq!(captured, b"prepared binding\n");
    }
}
