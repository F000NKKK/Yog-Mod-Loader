//! Dedicated supervisor health checks never enter the LSP or compiler queues.
use std::{io, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    task::JoinSet,
    time::timeout,
};
use yog_worker_channel::{Connection, Listener};

const MAX_PROBES: usize = 8;
const MAX_REQUEST: u32 = 4096;
const TIMEOUT: Duration = Duration::from_secs(2);

pub(super) async fn listen(listener: Option<Listener>) -> io::Result<()> {
    let Some(mut listener) = listener else {
        return std::future::pending().await;
    };
    let mut probes = JoinSet::new();
    loop {
        tokio::select! {
            _ = probes.join_next(), if !probes.is_empty() => {}
            accepted = listener.accept(), if probes.len() < MAX_PROBES => {
                let connection = accepted?;
                probes.spawn(probe(connection));
            }
        }
    }
}

pub(in super::super) async fn probe(mut connection: Connection) -> io::Result<()> {
    timeout(TIMEOUT, exchange(&mut connection))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "health probe timed out"))?
}

async fn exchange(connection: &mut Connection) -> io::Result<()> {
    let length = connection.read_u32().await?;
    if length == 0 || length > MAX_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid health frame length",
        ));
    }
    let mut payload = vec![0; length as usize];
    connection.read_exact(&mut payload).await?;
    let request: Value = serde_json::from_slice(&payload)?;
    if request != json!({"version":1,"op":"ping"}) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported health request",
        ));
    }
    let response = json!({
        "event":"ready",
        "version":1,
        "service":"yog-script-analyzer",
        "build":env!("CARGO_PKG_VERSION")
    });
    let bytes = serde_json::to_vec(&response)?;
    connection.write_u32(bytes.len() as u32).await?;
    connection.write_all(&bytes).await?;
    connection.shutdown().await
}
