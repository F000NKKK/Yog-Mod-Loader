//! Own the worker processes, verify the versioned health handshake, and restart
//! unexpected exits independently. No job is automatically replayed on crash.
use std::{
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tokio::{
    process::{ChildStdin, ChildStdout, Command},
    sync::{mpsc, watch},
    task::JoinSet,
};

use super::{
    component::InstalledWorker,
    profile::{RuntimeProfile, clean_stale},
    protocol::{self, VERSION},
};
use crate::frontend::{Role, cancellation, stop_worker, worker_name};

const MIN_BACKOFF: Duration = Duration::from_millis(100);
const MAX_BACKOFF: Duration = Duration::from_secs(5);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const HEALTH_PERIOD: Duration = Duration::from_secs(1);

struct Worker {
    child: yog_worker_channel::process::ManagedChild,
    channel: WorkerChannel,
}

enum WorkerChannel {
    Pipe {
        input: ChildStdin,
        output: ChildStdout,
    },
    Local(String),
}

impl Worker {
    async fn start(
        program: &Path,
        endpoint: Option<&str>,
        health: Option<&str>,
    ) -> Result<Self, String> {
        let mut command = Command::new(program);
        command.stderr(Stdio::inherit()).kill_on_drop(true);
        if let Some(endpoint) = endpoint {
            clean_stale(endpoint).await.map_err(|e| e.to_string())?;
            command
                .arg("--listen")
                .arg(endpoint)
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            if let Some(health) = health {
                clean_stale(health).await.map_err(|e| e.to_string())?;
                command.arg("--health-listen").arg(health);
            }
        } else {
            command
                .arg("--stdio")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
        }
        let mut child = yog_worker_channel::process::ManagedChild::spawn(&mut command)
            .map_err(|e| format!("{}: {e}", program.display()))?;
        let channel = match endpoint {
            Some(endpoint) => WorkerChannel::Local(health.unwrap_or(endpoint).into()),
            None => WorkerChannel::Pipe {
                input: child.stdin.take().ok_or("worker stdin missing")?,
                output: child.stdout.take().ok_or("worker stdout missing")?,
            },
        };
        Ok(Self { child, channel })
    }

    async fn health(&mut self, role: Role, version: Option<&str>) -> Result<String, String> {
        let future = async {
            match &mut self.channel {
                WorkerChannel::Pipe { input, output } => {
                    protocol::write(input, &json!({"version": VERSION,"op":"ping"})).await?;
                    protocol::read::<_, Value>(output).await
                }
                WorkerChannel::Local(endpoint) => {
                    let mut stream = connect_wait(endpoint).await?;
                    protocol::write(&mut stream, &json!({"version": VERSION,"op":"ping"})).await?;
                    protocol::read::<_, Value>(&mut stream).await
                }
            }
        };
        let ready = tokio::time::timeout(HEALTH_TIMEOUT, future)
            .await
            .map_err(|_| "worker health timeout".to_string())?
            .map_err(|e| e.to_string())?;
        if ready["event"] != "ready"
            || ready["version"] != VERSION
            || ready["service"] != worker_name(role)
            || version.is_some_and(|version| ready["build"] != version)
            || ready["build"].as_str().is_none_or(str::is_empty)
        {
            return Err("worker health handshake mismatch".into());
        }
        Ok(ready["build"]
            .as_str()
            .ok_or("worker build missing")?
            .to_owned())
    }

    async fn stop(&mut self) {
        if self.child.id().is_some() {
            let _ = stop_worker(&mut self.child).await;
        }
    }
}

async fn connect_wait(endpoint: &str) -> std::io::Result<yog_worker_channel::Connection> {
    loop {
        match yog_worker_channel::connect(endpoint).await {
            Ok(stream) => return Ok(stream),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                tokio::time::sleep(Duration::from_millis(50)).await
            }
            Err(e) => return Err(e),
        }
    }
}

async fn monitor(
    role: Role,
    coordinator: std::path::PathBuf,
    sdk: Option<yog_home::sdk::SdkSelection>,
    endpoint: Option<String>,
    health_endpoint: Option<String>,
    mut enabled: watch::Receiver<bool>,
    status: mpsc::Sender<Value>,
) {
    let mut generation = 0u64;
    let mut backoff = MIN_BACKOFF;
    while *enabled.borrow() {
        let began = Instant::now();
        let attempt = async {
            let (program, version) = resolve(role, &coordinator, sdk.as_ref())
                .map_err(|detail| ("unavailable", detail))?;
            Worker::start(&program, endpoint.as_deref(), health_endpoint.as_deref())
                .await
                .map(|worker| (worker, version))
                .map_err(|detail| ("unhealthy", detail))
        }
        .await;
        match attempt {
            Ok((mut worker, expected_version)) => {
                let health = worker.health(role, expected_version.as_deref()).await;
                if let Ok(build) = &health {
                    generation += 1;
                    let _ = status.send(json!({"event":"ready","service": worker_name(role),"pid":worker.child.id(),"generation":generation,"build":build,"endpoint": endpoint, "health": health_endpoint})).await;
                    let mut ticks = tokio::time::interval(HEALTH_PERIOD);
                    // The initial handshake just succeeded.
                    ticks.tick().await;
                    loop {
                        tokio::select! {
                            changed = enabled.changed() => {
                                if changed.is_err() || !*enabled.borrow() {
                                    worker.stop().await;
                                    return;
                                }
                            }
                            result = worker.child.wait() => {
                                let _ = status.send(json!({"event":"exited","service":worker_name(role),"detail":format!("{result:?}")})).await;
                                break;
                            }
                            _ = ticks.tick() => {
                                if let Err(detail) = worker.health(role, expected_version.as_deref()).await {
                                    let _ = status.send(json!({"event":"unhealthy","service":worker_name(role),"detail":detail})).await;
                                    worker.stop().await;
                                    break;
                                }
                            }
                        }
                    }
                } else {
                    let _ = status.send(json!({"event":"unhealthy","service":worker_name(role),"detail":health.err()})).await;
                    worker.stop().await;
                }
            }
            Err((event, detail)) => {
                let _ = status
                    .send(json!({"event":event,"service":worker_name(role),"detail":detail}))
                    .await;
            }
        }
        if began.elapsed() >= Duration::from_secs(10) {
            backoff = MIN_BACKOFF;
        }
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = enabled.changed() => if !*enabled.borrow() { return; }
        }
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

fn resolve(
    role: Role,
    coordinator: &Path,
    sdk: Option<&yog_home::sdk::SdkSelection>,
) -> Result<(std::path::PathBuf, Option<String>), String> {
    let worker = InstalledWorker::resolve_in(role, coordinator, sdk)?;
    Ok((worker.program, worker.version))
}

/// Foreground lifecycle entry for a launcher/installer. Each worker resolves
/// its own executable on restart; one missing component cannot stop the rest.
pub(crate) async fn supervise(local: bool) -> Result<(), String> {
    let profile = local.then(RuntimeProfile::locate).transpose()?;
    let _lease = profile
        .as_ref()
        .map(RuntimeProfile::lease)
        .transpose()
        .map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let states = super::control::Status::default();
    let (stop_send, mut stop_request) = mpsc::channel(1);
    let control = match &profile {
        Some(profile) => {
            Some(super::control::serve(profile, states.clone(), stop_send.clone()).await?)
        }
        None => None,
    };
    let (enable, enabled) = watch::channel(true);
    let (send, mut status) = mpsc::channel(16);
    let mut monitors = JoinSet::new();
    for role in [Role::Generator, Role::Compiler, Role::Analyzer] {
        if role == Role::Analyzer && !local {
            continue;
        }
        let endpoint = profile.as_ref().map(|p| p.endpoint(role)).transpose()?;
        let health_endpoint = if role == Role::Analyzer {
            profile
                .as_ref()
                .map(RuntimeProfile::analyzer_health)
                .transpose()?
        } else {
            None
        };
        monitors.spawn(monitor(
            role,
            exe.clone(),
            profile.as_ref().and_then(|p| p.sdk.clone()),
            endpoint,
            health_endpoint,
            enabled.clone(),
            send.clone(),
        ));
    }
    drop(send);
    let signal = cancellation();
    tokio::pin!(signal);
    loop {
        tokio::select! {
            event = status.recv() => match event {
                Some(event) => {
                    if let Some(name) = event["service"].as_str() {
                        states.write().await.insert(name.to_owned(), event.clone());
                    }
                    println!("{event}");
                },
                None => break,
            },
            _ = stop_request.recv() => break,
            result = &mut signal => {
                result.map_err(|e| e.to_string())?;
                break;
            }
        }
    }
    let _ = enable.send(false);
    while monitors.join_next().await.is_some() {}
    if let Some(control) = control {
        control.abort();
        let _ = control.await;
    }
    // Process termination may bypass Listener::drop. Only the still-held
    // profile lease permits cleaning the endpoints of reaped workers.
    if let Some(profile) = &profile {
        for role in [Role::Generator, Role::Compiler, Role::Analyzer] {
            clean_stale(&profile.endpoint(role)?)
                .await
                .map_err(|e| e.to_string())?;
        }
        clean_stale(&profile.analyzer_health()?)
            .await
            .map_err(|e| e.to_string())?;
        clean_stale(&profile.control()?)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
