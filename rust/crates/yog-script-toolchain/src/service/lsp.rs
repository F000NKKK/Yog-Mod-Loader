//! Transport adapter for editors that already support standard LSP stdio.
//! The analyzer is always the independently supervised process.
use std::io;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

pub(crate) async fn run() -> Result<(), String> {
    let server = super::control::analyzer_connection().await?;
    relay(tokio::io::stdin(), tokio::io::stdout(), server)
        .await
        .map_err(|error| error.to_string())
}

async fn relay<R, W, S>(mut input: R, mut output: W, server: S) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut read, mut write) = tokio::io::split(server);
    let forward = async {
        tokio::io::copy(&mut input, &mut write).await?;
        write.shutdown().await
    };
    let backward = async {
        tokio::io::copy(&mut read, &mut output).await?;
        output.flush().await
    };
    tokio::pin!(forward, backward);
    tokio::select! {
        result = &mut backward => result,
        result = &mut forward => {
            result?;
            backward.await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, duplex};

    #[tokio::test]
    async fn relay_preserves_bytes_and_drains_responses_after_editor_eof() {
        let request = b"Content-Length: 2\r\n\r\n{}";
        let response = b"Content-Length: 4\r\n\r\nnull";
        let (mut editor, input) = duplex(64);
        let (output, mut responses) = duplex(64);
        let (local, mut analyzer) = duplex(64);
        let task = tokio::spawn(relay(input, output, local));
        editor.write_all(request).await.unwrap();
        editor.shutdown().await.unwrap();
        let mut got = Vec::new();
        analyzer.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, request);
        analyzer.write_all(response).await.unwrap();
        analyzer.shutdown().await.unwrap();
        let mut got = Vec::new();
        responses.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, response);
        task.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn analyzer_disconnect_returns_even_with_editor_input_open() {
        let (_editor, input) = duplex(64);
        let (output, mut responses) = duplex(64);
        let (local, mut analyzer) = duplex(64);
        let task = tokio::spawn(relay(input, output, local));
        analyzer.write_all(b"last response").await.unwrap();
        drop(analyzer);
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let mut got = Vec::new();
        responses.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, b"last response");
    }
}
