//! Tokio transport for independent LSP sessions admitted by the same-user
//! local listener. The sync dispatcher remains the sole owner of its session.

mod framing;
pub(super) mod health;

use std::{io, sync::Arc};
use tokio::{
    io::BufReader,
    sync::{Semaphore, mpsc},
    task::{self, JoinSet},
};
use yog_worker_channel::{Connection, Listener};

use super::super::{Event, dispatch};
use super::{CPU_LANES, EVENT_CAPACITY, MAX_SESSIONS, SessionLifetime, Workers};
use framing::{FrameWriter, read_frames, write_frames};

pub(super) async fn listen(endpoint: &str, health_endpoint: Option<&str>) -> io::Result<()> {
    let listener = Listener::bind(endpoint)?;
    let health_listener = health_endpoint.map(Listener::bind).transpose()?;
    tokio::select! {
        result = listen_until(listener, shutdown_signal()) => result,
        result = health::listen(health_listener) => result,
    }
}

async fn listen_until(
    mut listener: Listener,
    shutdown: impl std::future::Future<Output = io::Result<()>>,
) -> io::Result<()> {
    let cpu = Arc::new(Semaphore::new(CPU_LANES));
    let mut sessions = JoinSet::new();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            result = &mut shutdown => return result,
            result = sessions.join_next(), if !sessions.is_empty() => {
                match result {
                    Some(Ok(Err(error))) => yog_logging::error!("Analyzer local session ended: {error}"),
                    Some(Err(error)) => yog_logging::error!("Analyzer local session failed: {error}"),
                    _ => {}
                }
            }
            accepted = listener.accept(), if sessions.len() < MAX_SESSIONS => {
                let connection = accepted?;
                sessions.spawn(serve_connection(connection, Arc::clone(&cpu)));
            }
        }
    }
}

#[cfg(unix)]
async fn shutdown_signal() -> io::Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        _ = terminate.recv() => Ok(()),
    }
}

#[cfg(not(unix))]
async fn shutdown_signal() -> io::Result<()> {
    tokio::signal::ctrl_c().await
}

enum End {
    Dispatch(Result<io::Result<()>, task::JoinError>),
    Input(io::Result<()>),
    Output(io::Result<()>),
}

/// A dropped session task must not strand its blocking dispatcher on recv.
struct DisconnectGuard {
    lifetime: Arc<SessionLifetime>,
    events: mpsc::Sender<Event>,
}

impl Drop for DisconnectGuard {
    fn drop(&mut self) {
        self.lifetime.close();
        // When the channel is full, an existing event already wakes the
        // dispatcher, which observes the closed marker before handling it.
        let _ = self.events.try_send(Event::End);
    }
}

/// A single connected client gets a fresh session and diagnostic generation.
pub(super) async fn serve_connection(
    connection: Connection,
    cpu: Arc<Semaphore>,
) -> io::Result<()> {
    let lifetime = SessionLifetime::new();
    let (events, input) = mpsc::channel(EVENT_CAPACITY);
    let _disconnect = DisconnectGuard {
        lifetime: Arc::clone(&lifetime),
        events: events.clone(),
    };
    let runtime = tokio::runtime::Handle::current();
    let workers = Workers::spawn(&runtime, &events, &lifetime, &cpu);
    let (output, frames) = FrameWriter::channel();
    let dispatch_lifetime = Arc::clone(&lifetime);
    let mut dispatcher =
        task::spawn_blocking(move || dispatch(input, workers, dispatch_lifetime, output));
    let (reader, writer) = tokio::io::split(connection);
    let mut read = Box::pin(read_frames(BufReader::new(reader), events.clone()));
    let mut write = Box::pin(write_frames(writer, frames));

    let ended = tokio::select! {
        result = &mut dispatcher => End::Dispatch(result),
        result = &mut read => End::Input(result),
        result = &mut write => End::Output(result),
    };
    lifetime.close();
    drop(read);
    match ended {
        End::Dispatch(result) => {
            // Normal LSP exit drains already committed responses before close.
            let result = result.map_err(io::Error::other)?;
            result.and(write.await)
        }
        End::Input(result) => {
            // Dropping the output consumer unblocks a dispatcher writing to a
            // client that stopped reading. An End wakes an idle dispatcher.
            drop(write);
            let _ = finish_peer(events, dispatcher).await?;
            // Broken pipe after peer close is expected, but a dispatcher panic
            // still surfaces through finish_peer.
            result
        }
        End::Output(result) => {
            drop(write);
            let dispatch_result = finish_peer(events, dispatcher).await?;
            // Normal output completion can race with the dispatcher's return.
            // In that case preserve its LSP exit status, rather than reporting
            // success for exit-before-shutdown.
            result.and(dispatch_result)
        }
    }
}

async fn finish_peer(
    events: mpsc::Sender<Event>,
    dispatcher: task::JoinHandle<io::Result<()>>,
) -> io::Result<io::Result<()>> {
    let _ = events.send(Event::End).await;
    drop(events);
    dispatcher.await.map_err(io::Error::other)
}
