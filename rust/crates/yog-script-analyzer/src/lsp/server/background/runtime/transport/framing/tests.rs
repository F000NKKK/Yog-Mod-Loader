use super::*;
use serde_json::json;
use tokio::io::BufReader;

#[tokio::test]
async fn interoperates_with_standard_framing_and_refuses_truncated_or_oversized_frames() {
    let mut bytes = Vec::new();
    let value = json!({"name":"Éditeur 🦀"});
    substrate_framing::write_frame(&mut bytes, &value).unwrap();
    bytes.splice(
        0..0,
        b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\n"
            .iter()
            .copied(),
    );
    let mut input = BufReader::new(bytes.as_slice());
    assert_eq!(read_frame(&mut input).await.unwrap(), Some(value));
    assert_eq!(read_frame(&mut input).await.unwrap(), None);
    for malformed in [
        b"Content-Length: 9\r\n\r\n{}".as_slice(),
        b"Content-Length: 2\r\n".as_slice(),
        b"Content-Length: 2\r\nContent-Length: 3\r\n\r\n{}".as_slice(),
        b"Content-Length: 999999999999\r\n\r\n".as_slice(),
    ] {
        assert!(read_frame(&mut BufReader::new(malformed)).await.is_err());
    }
    let huge = vec![b'a'; MAX_HEADERS + 1];
    assert!(
        read_frame(&mut BufReader::new(huge.as_slice()))
            .await
            .is_err()
    );
}
