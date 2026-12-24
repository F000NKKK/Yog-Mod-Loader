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

pub(crate) fn ready(status: &Value) -> bool {
    if status["event"] != "status"
        || status["version"] != VERSION
        || status["build"] != env!("CARGO_PKG_VERSION")
    {
        return false;
    }
    let Some(services) = status["services"].as_array() else {
        return false;
    };
    [Role::Generator, Role::Compiler, Role::Analyzer]
        .iter()
        .all(|role| {
            services
                .iter()
                .any(|entry| entry["service"] == worker_name(*role) && entry["event"] == "ready")
        })
}

/// Launch a background, version/profile-bound supervisor and wait for its
/// actual health handshake. An existing compatible supervisor is reused.
pub(crate) async fn start() -> Result<(), String> {
    let profile = RuntimeProfile::locate()?;
    let _maintenance = profile
        .maintenance()
        .map_err(|e| format!("product maintenance is in progress: {e}"))?;
    let first = ask(&profile, "status").await;
    if first.as_ref().is_ok_and(ready) {
        return Ok(());
    }
    match first {
        Ok(status) => {
            if status["event"] != "status"
                || status["version"] != VERSION
                || status["build"] != env!("CARGO_PKG_VERSION")
            {
                return Err(
                    "supervisor is incompatible; stop the old version via its own CLI".into(),
                );
            }
        }
        Err(e) if unavailable(&e) => {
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
            // SAFETY: setsid is async-signal-safe and the closure touches no
            // parent state; the background supervisor owns its session.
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
        }
        Err(e) => return Err(e.to_string()),
    }
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            match ask(&profile, "status").await {
                Ok(status) if ready(&status) => return Ok(()),
                Ok(_) => {}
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
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            match ask(&profile, "stop").await {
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

pub(crate) async fn execute(role: Role, args: &[String]) -> Result<i32, String> {
    start().await?;
    let profile = RuntimeProfile::locate()?;
    super::client::execute(role, &profile.endpoint(role)?, args).await
}
