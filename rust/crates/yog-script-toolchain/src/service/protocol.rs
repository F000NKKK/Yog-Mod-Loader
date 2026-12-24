//! Versioned, length-framed local IPC for worker control and diagnostics.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(super) const VERSION: u16 = 1;
// Defensive transport bound, not a limit on build output (output is streamed).
const MAX_FRAME: usize = 1024 * 1024;

#[derive(Debug, Deserialize)]
pub(super) struct Request {
    pub version: u16,
    #[serde(flatten)]
    pub operation: Operation,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(super) enum Operation {
    Ping,
    Run {
        id: u64,
        cwd: std::path::PathBuf,
        args: Vec<String>,
        #[serde(default)]
        environment: super::environment::JobEnvironment,
    },
    Cancel {
        id: u64,
    },
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(super) enum Event<'a> {
    Ready {
        version: u16,
        service: &'a str,
        build: &'a str,
    },
    Started {
        id: u64,
    },
    Output {
        id: u64,
        stream: &'a str,
        bytes: &'a [u8],
    },
    Finished {
        id: u64,
        code: i32,
    },
    Error {
        detail: String,
    },
}

pub(super) async fn read<R: AsyncRead + Unpin, T: DeserializeOwned>(
    reader: &mut R,
) -> std::io::Result<T> {
    let len = reader.read_u32().await? as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(std::io::Error::other("invalid worker frame length"));
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body).await?;
    serde_json::from_slice(&body).map_err(std::io::Error::other)
}

pub(super) async fn write<W: AsyncWrite + Unpin, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> std::io::Result<()> {
    let body = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    if body.len() > MAX_FRAME {
        return Err(std::io::Error::other("worker frame too large"));
    }
    writer.write_u32(body.len() as u32).await?;
    writer.write_all(&body).await?;
    writer.flush().await
}
