//! Lifecycle control for the current product/version. Used by the CLI and
//! available to a catalogue-driven Installer through machine-readable commands.
use super::{
    profile::{RuntimeProfile, clean_stale},
    protocol::{self, VERSION},
};
use crate::frontend::{Role, worker_name};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs::OpenOptions, io, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    sync::{RwLock, mpsc},
    task::JoinHandle,
};

pub(super) type Status = Arc<RwLock<BTreeMap<String, Value>>>;

pub(super) async fn serve(
    profile: &RuntimeProfile,
    states: Status,
    stop: mpsc::Sender<()>,
) -> Result<JoinHandle<()>, String> {
    let endpoint = profile.control()?;
    clean_stale(&endpoint).await.map_err(|e| e.to_string())?;
    let mut listener = yog_worker_channel::Listener::bind(&endpoint).map_err(|e| e.to_string())?;
    Ok(tokio::spawn(async move {
        while let Ok(mut stream) = listener.accept().await {
            let states = states.clone();
            let stop = stop.clone();
            tokio::spawn(async move {
                let Ok(Ok(request)) = tokio::time::timeout(
                    Duration::from_secs(3),
                    protocol::read::<_, Value>(&mut stream),
                )
                .await
                else {
                    return;
                };
                if request["version"] != VERSION {
                    let _ = protocol::write(
                        &mut stream,
                        &json!({"event":"error","detail":"incompatible supervisor version"}),
                    )
                    .await;
                    return;
                }
                match request["op"].as_str() {
                    Some("status") => {
                        let services: Vec<_> = states.read().await.values().cloned().collect();
                        let _ = protocol::write(&mut stream, &json!({"event":"status","version":VERSION,"build":env!("CARGO_PKG_VERSION"),"services":services})).await;
                    }
                    Some("stop") => {
                        let _ = protocol::write(
                            &mut stream,
                            &json!({"event":"stopping","version":VERSION}),
                        )
                        .await;
                        let _ = stop.send(()).await;
                    }
                    _ => {
                        let _ = protocol::write(
                            &mut stream,
                            &json!({"event":"error","detail":"unknown supervisor command"}),
                        )
                        .await;
                    }
                }
            });
        }
        let _ = stop.send(()).await;
    }))
}

async fn ask(profile: &RuntimeProfile, op: &str) -> io::Result<Value> {
    let endpoint = profile.control().map_err(io::Error::other)?;
    let mut stream = yog_worker_channel::connect(&endpoint).await?;
    protocol::write(&mut stream, &json!({"version":VERSION,"op":op})).await?;
    tokio::time::timeout(Duration::from_secs(3), protocol::read(&mut stream))
        .await
        .map_err(|_| io::Error::other("supervisor reply timeout"))?
}

fn unavailable(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

const ALL_SERVICES: &[Role] = &[Role::Generator, Role::Compiler, Role::Analyzer];
const START_TIMEOUT: Duration = Duration::from_secs(12);

fn compatible(status: &Value) -> bool {
    status["event"] == "status"
        && status["version"] == VERSION
        && status["build"] == env!("CARGO_PKG_VERSION")
}

fn ready_for(status: &Value, roles: &[Role]) -> bool {
    compatible(status)
        && roles
            .iter()
            .all(|role| service(status, *role).is_some_and(|entry| entry["event"] == "ready"))
}

fn service(status: &Value, role: Role) -> Option<&Value> {
    status["services"]
        .as_array()?
        .iter()
        .find(|entry| entry["service"] == worker_name(role))
}

pub(crate) fn ready(status: &Value) -> bool {
    ready_for(status, ALL_SERVICES)
}

fn verify(status: &Value) -> Result<(), String> {
    if compatible(status) {
        Ok(())
    } else {
        Err("supervisor is incompatible; stop the old version via its own CLI".into())
    }
}

async fn startup(profile: &RuntimeProfile) -> Result<std::fs::File, String> {
    tokio::time::timeout(START_TIMEOUT, async {
        loop {
            match profile.startup() {
                Ok(lease) => return Ok(lease),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.to_string()),
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| "another client is still starting the supervisor".to_string())?
}

fn spawn_supervisor(profile: &RuntimeProfile) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(profile.dir.join("supervisor.log"))
        .map_err(|e| e.to_string())?;
    let mut command = tokio::process::Command::new(exe);
    command
        .args(["services", "supervise", "--local"])
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(log))
        .kill_on_drop(false);
    #[cfg(unix)]
    // SAFETY: setsid is async-signal-safe; the background supervisor owns its session.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
        .spawn()
        .map_err(|e| format!("start supervisor: {e}"))?;
    Ok(())
}

async fn ensure_supervisor(profile: &RuntimeProfile) -> Result<(), String> {
    // Clients serialize only startup, not job execution or worker readiness.
    // The Installer has its own lock so no service can start during maintenance.
    let _startup = startup(profile).await?;
    let _maintenance = profile
        .maintenance()
        .map_err(|e| format!("product maintenance is in progress: {e}"))?;
    match ask(profile, "status").await {
        Ok(status) => return verify(&status),
        Err(e) if unavailable(&e) => match profile.lease() {
            Ok(lease) => {
                drop(lease);
                spawn_supervisor(profile)?;
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e.to_string()),
        },
        Err(e) => return Err(e.to_string()),
    }
    wait_for(profile, &[]).await
}

async fn wait_for(profile: &RuntimeProfile, roles: &[Role]) -> Result<(), String> {
    tokio::time::timeout(START_TIMEOUT, async {
        loop {
            match ask(profile, "status").await {
                Ok(status) => {
                    verify(&status)?;
                    if ready_for(&status, roles) {
                        return Ok(());
                    }
                    for role in roles {
                        if let Some(entry) = service(&status, *role)
                            && entry["event"] == "unavailable"
                        {
                            return Err(format!(
                                "{}: {}",
                                worker_name(*role),
                                entry["detail"].as_str().unwrap_or("unavailable")
                            ));
                        }
                    }
                }
                Err(e) if unavailable(&e) => {}
                Err(e) => return Err(e.to_string()),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| {
        format!(
            "supervisor did not become ready; see {}",
            profile.dir.join("supervisor.log").display()
        )
    })?
}

/// Explicit lifecycle startup requires all three services, unlike a grouped job.
pub(crate) async fn start() -> Result<(), String> {
    let profile = RuntimeProfile::locate()?;
    ensure_supervisor(&profile).await?;
    wait_for(&profile, ALL_SERVICES).await
}

/// Query live status for this profile, not a stored PID.
pub(crate) async fn status() -> Result<Value, String> {
    let profile = RuntimeProfile::locate()?;
    match ask(&profile, "status").await {
        Ok(status) => Ok(status),
        Err(e) if unavailable(&e) => Ok(json!({"event":"status","version":VERSION,"services":[]})),
        Err(e) => Err(e.to_string()),
    }
}

/// Intentional stop; the supervisor disables restart before stopping workers.
pub(crate) async fn stop() -> Result<(), String> {
    let profile = RuntimeProfile::locate()?;
    stop_profile(&profile).await
}

/// Installer calls this while holding the same product maintenance lease,
/// so no new SDK supervisor can start during the scan or replacement.
pub(crate) async fn stop_all() -> Result<(), String> {
    let mut tasks = tokio::task::JoinSet::new();
    for profile in RuntimeProfile::all_current()? {
        tasks.spawn(async move { stop_profile(&profile).await });
    }
    let mut errors = Vec::new();
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => errors.push(error),
            Err(error) => errors.push(error.to_string()),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

async fn stop_profile(profile: &RuntimeProfile) -> Result<(), String> {
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            match ask(profile, "stop").await {
                Ok(reply) if reply["event"] == "stopping" => return Ok(()),
                Ok(reply) => return Err(format!("invalid stop response: {reply}")),
                Err(e) if unavailable(&e) => {
                    // A concurrently starting supervisor may hold the lease
                    // before its control endpoint is ready.
                    if let Ok(guard) = profile.lease() {
                        drop(guard);
                        return Ok(());
                    }
                }
                Err(e) => return Err(e.to_string()),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| "supervisor did not acknowledge stop".to_string())??;
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            // The lock is kernel-owned and released only after all monitors stop.
            if let Ok(guard) = profile.lease() {
                drop(guard);
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| "supervisor did not stop".to_string())
}

/// Open a fresh standard LSP session on the supervised analyzer. The
/// transport adapter does not host analysis or replay a disconnected session.
pub(crate) async fn analyzer_connection() -> Result<yog_worker_channel::Connection, String> {
    let profile = RuntimeProfile::locate()?;
    ensure_supervisor(&profile).await?;
    wait_for(&profile, &[Role::Analyzer]).await?;
    let endpoint = profile.endpoint(Role::Analyzer)?;
    yog_worker_channel::connect(&endpoint)
        .await
        .map_err(|e| format!("{endpoint}: {e}"))
}

pub(crate) async fn execute(role: Role, args: &[String]) -> Result<i32, String> {
    execute_with_output(role, args, tokio::io::stdout()).await
}

pub(super) async fn execute_with_output<W: tokio::io::AsyncWrite + Unpin>(
    role: Role,
    args: &[String],
    output: W,
) -> Result<i32, String> {
    let profile = RuntimeProfile::locate()?;
    ensure_supervisor(&profile).await?;
    wait_for(&profile, &[role]).await?;
    super::client::execute_with_output(role, &profile.endpoint(role)?, args, output).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_analyzer_does_not_gate_other_workers() {
        let status = json!({"event":"status","version":VERSION,"build":env!("CARGO_PKG_VERSION"),"services":[
            {"service":"yog-script-generator","event":"ready"},
            {"service":"yog-script-compiler","event":"ready"},
            {"service":"yog-script-analyzer","event":"unavailable","detail":"not installed"}
        ]});
        assert!(ready_for(&status, &[Role::Generator]));
        assert!(ready_for(&status, &[Role::Compiler]));
        assert!(!ready_for(&status, &[Role::Analyzer]));
        assert!(!ready(&status));
        let mut wrong = status;
        wrong["build"] = json!("wrong");
        assert!(!ready_for(&wrong, &[]));
    }
}
