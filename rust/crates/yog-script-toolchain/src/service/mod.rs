//! Local IPC transport, separate from the framed job protocol.
mod client;
mod component;
pub(crate) mod control;
mod environment;
pub(crate) mod lsp;
pub(crate) use client::execute;
#[cfg(unix)]
pub(crate) mod guardian;
mod profile;
mod protocol;
pub(crate) const WORKER_PROTOCOL_VERSION: u16 = protocol::VERSION;
mod session;
#[cfg(windows)]
pub(crate) mod stdio_inheritance;
mod supervisor;
use crate::frontend::Role;
use std::sync::Arc;
pub(crate) use supervisor::supervise;
use tokio::sync::Semaphore;

pub(crate) async fn listen(role: Role, build: &'static str, endpoint: &str) -> Result<(), String> {
    let mut listener =
        yog_worker_channel::Listener::bind(endpoint).map_err(|e| format!("worker channel: {e}"))?;
    let lease = Arc::new(Semaphore::new(
        std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get),
    ));
    loop {
        let stream = listener.accept().await.map_err(|e| e.to_string())?;
        let lease = lease.clone();
        tokio::spawn(async move {
            let _ = session::serve(role, build, stream, lease).await;
        });
    }
}

/// A direct inherited channel uses the same protocol as local sockets. This is
/// useful for an IDE-owned service or a supervisor's initial handshake.
pub(crate) async fn stdio(role: Role, build: &'static str) -> Result<(), String> {
    let stream = tokio::io::join(tokio::io::stdin(), tokio::io::stdout());
    session::serve(role, build, stream, Arc::new(Semaphore::new(1)))
        .await
        .map_err(|e| e.to_string())
}
