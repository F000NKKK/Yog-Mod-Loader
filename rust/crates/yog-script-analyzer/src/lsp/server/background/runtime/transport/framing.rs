//! Asynchronous Content-Length framing for local LSP, with bounded input and
//! output. The sync dispatcher uses the existing substrate frame writer.

use super::super::super::Event;
use serde_json::Value;
use std::{io, time::Duration};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
    time::timeout,
};

// Generous limits keep malformed local peers from reserving unbounded memory.
const MAX_HEADERS: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024 * 1024;
const OUTPUT_FRAMES: usize = 8;
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

fn invalid(detail: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail)
}

async fn frame_length(input: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Option<usize>> {
    let mut length = None;
    let mut remaining = MAX_HEADERS;
    let mut line = Vec::new();
    loop {
        line.clear();
        // `take` ensures an unterminated header cannot grow the buffer.
        let bytes = (&mut *input)
            .take(remaining as u64)
            .read_until(b'\n', &mut line)
            .await?;
        if bytes == 0 {
            return if remaining == MAX_HEADERS {
                Ok(None)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }
        remaining -= bytes;
        if !line.ends_with(b"\n") || remaining == 0 {
            return Err(invalid("LSP header is incomplete or too large"));
        }
        let header = std::str::from_utf8(&line)
            .map_err(|_| invalid("LSP header is not UTF-8"))?
            .trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            break;
        }
        let (name, value) = header
            .split_once(':')
            .ok_or_else(|| invalid("invalid LSP header"))?;
        if name.trim().eq_ignore_ascii_case("content-length") {
            if length.is_some() {
                return Err(invalid("duplicate LSP Content-Length"));
            }
            let bytes: usize = value
                .trim()
                .parse()
                .map_err(|_| invalid("invalid LSP Content-Length"))?;
            if bytes > MAX_BODY {
                return Err(invalid("LSP body exceeds local frame limit"));
            }
            length = Some(bytes);
        }
    }
    length
        .ok_or_else(|| invalid("LSP frame has no Content-Length"))
        .map(Some)
}

pub(super) async fn read_frame(
    input: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<Option<Value>> {
    let Some(length) = frame_length(input).await? else {
        return Ok(None);
    };
    let mut body = vec![0; length];
    input.read_exact(&mut body).await?;
    serde_json::from_slice(&body).map(Some).map_err(Into::into)
}

pub(super) async fn read_frames(
    mut input: impl AsyncBufRead + Unpin,
    events: mpsc::Sender<Event>,
) -> io::Result<()> {
    while let Some(frame) = read_frame(&mut input).await? {
        if events.send(Event::Frame(frame)).await.is_err() {
            break;
        }
    }
    Ok(())
}

pub(super) struct FrameWriter {
    pending: Vec<u8>,
    sender: mpsc::Sender<Vec<u8>>,
}

impl FrameWriter {
    pub(super) fn channel() -> (Self, mpsc::Receiver<Vec<u8>>) {
        let (sender, receiver) = mpsc::channel(OUTPUT_FRAMES);
        (
            Self {
                pending: Vec::new(),
                sender,
            },
            receiver,
        )
    }
}

impl io::Write for FrameWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let remaining = (MAX_BODY + MAX_HEADERS).saturating_sub(self.pending.len());
        if data.len() > remaining {
            return Err(invalid("LSP output exceeds local frame limit"));
        }
        self.pending.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            self.sender
                .blocking_send(std::mem::take(&mut self.pending))
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
        Ok(())
    }
}

pub(super) async fn write_frames(
    mut output: impl AsyncWrite + Unpin,
    mut frames: mpsc::Receiver<Vec<u8>>,
) -> io::Result<()> {
    while let Some(frame) = frames.recv().await {
        timeout(WRITE_TIMEOUT, async {
            output.write_all(&frame).await?;
            output.flush().await
        })
        .await
        .map_err(|_| io::ErrorKind::TimedOut)??;
    }
    output.shutdown().await
}

#[cfg(test)]
mod tests;
