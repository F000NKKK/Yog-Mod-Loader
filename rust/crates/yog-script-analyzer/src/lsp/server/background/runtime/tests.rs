use std::{io::Cursor, sync::Arc, time::Duration};

use serde_json::{Value, json};
use substrate_framing::{read_frame, write_frame};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream},
    sync::Semaphore,
    time::timeout,
};

use super::transport;

async fn send(stream: &mut DuplexStream, value: Value) {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &value).unwrap();
    stream.write_all(&bytes).await.unwrap();
}

async fn read(stream: &mut DuplexStream) -> Value {
    // The test intentionally uses the existing substrate decoder, not the
    // implementation's asynchronous input frame decoder.
    let mut header = Vec::new();
    loop {
        header.push(stream.read_u8().await.unwrap());
        if header.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let headers = std::str::from_utf8(&header).unwrap();
    let len = headers
        .strip_prefix("Content-Length: ")
        .unwrap()
        .trim()
        .parse::<usize>()
        .unwrap();
    let mut body = vec![0; len];
    stream.read_exact(&mut body).await.unwrap();
    header.extend(body);
    read_frame(&mut Cursor::new(header)).unwrap().unwrap()
}

async fn ask(stream: &mut DuplexStream, id: u32, method: &str, params: Value) -> Value {
    send(
        stream,
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
    )
    .await;
    timeout(Duration::from_secs(5), async {
        loop {
            let frame = read(stream).await;
            if frame["id"] == id {
                assert!(frame.get("error").is_none(), "{frame}");
                return frame["result"].clone();
            }
            assert_eq!(frame["method"], "textDocument/publishDiagnostics");
        }
    })
    .await
    .unwrap()
}

async fn initialize(stream: &mut DuplexStream) {
    let result = ask(stream, 1, "initialize", json!({"capabilities":{}})).await;
    assert_eq!(result["capabilities"]["positionEncoding"], "utf-16");
    send(
        stream,
        json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
    )
    .await;
}

async fn open(stream: &mut DuplexStream, uri: &str, source: &str) {
    send(stream,json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"yog-script","version":1,"text":source}}})).await;
}

async fn hover(stream: &mut DuplexStream, id: u32, uri: &str) -> Value {
    ask(
        stream,
        id,
        "textDocument/hover",
        json!({"textDocument":{"uri":uri},"position":{"line":2,"character":14}}),
    )
    .await
}

async fn exit(stream: &mut DuplexStream) {
    assert!(ask(stream, 99, "shutdown", Value::Null).await.is_null());
    send(
        stream,
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_local_sessions_isolate_unsaved_state_and_survive_disconnects() {
    let cpu = Arc::new(Semaphore::new(4));
    let mut a = connect(&cpu);
    let mut b = connect(&cpu);
    initialize(&mut a.0).await;
    initialize(&mut b.0).await;
    let uri = url::Url::from_file_path(std::env::temp_dir().join("daemon-isolation.ys"))
        .unwrap()
        .to_string();
    let a_text = "/// First session.\ni32 Read(i32 value) => value;\ni32 Use() => Read(3);";
    let b_text = "/// Second session.\ni32 Read(i32 value) => value;\ni32 Use() => Read(3);";
    open(&mut a.0, &uri, a_text).await;
    open(&mut b.0, &uri, b_text).await;
    assert!(
        hover(&mut a.0, 2, &uri)
            .await
            .to_string()
            .contains("First session.")
    );
    assert!(
        hover(&mut b.0, 2, &uri)
            .await
            .to_string()
            .contains("Second session.")
    );
    let updated = a_text.replace("First session.", "Edited first.");
    send(&mut a.0,json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":updated}]}})).await;
    assert!(
        hover(&mut a.0, 3, &uri)
            .await
            .to_string()
            .contains("Edited first.")
    );
    assert!(
        hover(&mut b.0, 3, &uri)
            .await
            .to_string()
            .contains("Second session.")
    );

    // An abrupt disconnect with work in flight must not terminate the daemon.
    send(&mut a.0,json!({"jsonrpc":"2.0","id":4,"method":"textDocument/codeLens","params":{"textDocument":{"uri":uri}}})).await;
    drop(a.0);
    timeout(Duration::from_secs(5), a.1)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        hover(&mut b.0, 4, &uri)
            .await
            .to_string()
            .contains("Second session.")
    );

    let mut c = connect(&cpu);
    initialize(&mut c.0).await;
    assert!(
        hover(&mut c.0, 2, &uri).await.is_null(),
        "no buffer state inherited from A or B"
    );
    c.0.write_all(b"Content-Length: 999999999999\r\n\r\n")
        .await
        .unwrap();
    let error = timeout(Duration::from_secs(5), c.1)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(
        hover(&mut b.0, 5, &uri)
            .await
            .to_string()
            .contains("Second session.")
    );
    exit(&mut b.0).await;
    timeout(Duration::from_secs(5), b.1)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

fn connect(cpu: &Arc<Semaphore>) -> (DuplexStream, tokio::task::JoinHandle<std::io::Result<()>>) {
    let (client, server) = tokio::io::duplex(64 * 1024);
    (
        client,
        tokio::spawn(transport::serve_connection(
            Box::new(server),
            Arc::clone(cpu),
        )),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnect_releases_worker_waiting_for_shared_cpu_capacity() {
    use super::super::super::Session;
    use super::super::{Job, Work};
    use super::{SessionLifetime, worker};
    use std::sync::atomic::AtomicBool;
    let cpu = Arc::new(Semaphore::new(0));
    let lifetime = SessionLifetime::new();
    let (send_jobs, jobs) = tokio::sync::mpsc::channel(1);
    let (events, _outcomes) = tokio::sync::mpsc::channel(1);
    let handle = tokio::spawn(worker(jobs, events, Arc::clone(&lifetime), cpu));
    send_jobs
        .send(Job {
            snapshot: Session::default(),
            epoch: 0,
            work: Work::Request {
                id: json!(1),
                method: "textDocument/codeLens".into(),
                params: Value::Null,
                cancelled: Arc::new(AtomicBool::new(false)),
            },
        })
        .await
        .unwrap();
    // Give the worker a chance to enter its capacity wait; the sender stays
    // open, so finishing is caused by disconnect, not end-of-queue.
    tokio::task::yield_now().await;
    lifetime.close();
    timeout(Duration::from_secs(2), handle)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exit_before_shutdown_reports_session_error_not_daemon_failure() {
    let cpu = Arc::new(Semaphore::new(4));
    let mut invalid = connect(&cpu);
    initialize(&mut invalid.0).await;
    send(
        &mut invalid.0,
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    )
    .await;
    let error = timeout(Duration::from_secs(5), invalid.1)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("exit before shutdown"));
    let mut fresh = connect(&cpu);
    initialize(&mut fresh.0).await;
    exit(&mut fresh.0).await;
    timeout(Duration::from_secs(5), fresh.1)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

async fn health_request(request: Value) -> (std::io::Result<()>, Vec<u8>) {
    let (mut client, server) = tokio::io::duplex(8192);
    let response = tokio::spawn(transport::health::probe(Box::new(server)));
    let bytes = serde_json::to_vec(&request).unwrap();
    client.write_u32(bytes.len() as u32).await.unwrap();
    client.write_all(&bytes).await.unwrap();
    let mut buffer = Vec::new();
    client.read_to_end(&mut buffer).await.unwrap();
    (response.await.unwrap(), buffer)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn health_responds_independently_of_all_lsp_slots_and_cpu_lanes() {
    // All clients are active and all compiler permits are unavailable.
    let cpu = Arc::new(Semaphore::new(0));
    let mut clients = Vec::new();
    for _ in 0..super::MAX_SESSIONS {
        let mut client = connect(&cpu);
        initialize(&mut client.0).await;
        clients.push(client);
    }
    let (result, buffer) = timeout(
        Duration::from_secs(1),
        health_request(json!({"version":1,"op":"ping"})),
    )
    .await
    .unwrap();
    result.unwrap();
    let length = u32::from_be_bytes(buffer[..4].try_into().unwrap()) as usize;
    assert_eq!(length, buffer.len() - 4);
    assert_eq!(
        serde_json::from_slice::<Value>(&buffer[4..]).unwrap(),
        json!({"event":"ready","version":1,"service":"yog-script-analyzer","build":env!("CARGO_PKG_VERSION")}),
    );
    for (client, session) in clients {
        drop(client);
        timeout(Duration::from_secs(5), session)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn health_refuses_bad_versions_and_operations_and_survives_bad_frames() {
    for request in [
        json!({"version":2,"op":"ping"}),
        json!({"version":1,"op":"shutdown"}),
        json!({"version":1,"op":"ping","extra":true}),
    ] {
        let (result, buffer) = health_request(request).await;
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        assert!(buffer.is_empty());
    }
    let (mut client, server) = tokio::io::duplex(16);
    let response = tokio::spawn(transport::health::probe(Box::new(server)));
    client.write_u32(4097).await.unwrap();
    assert_eq!(
        response.await.unwrap().unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );

    let (_client, server) = tokio::io::duplex(16);
    let response = tokio::spawn(transport::health::probe(Box::new(server)));
    assert_eq!(
        timeout(Duration::from_secs(3), response)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::TimedOut
    );
    health_request(json!({"version":1,"op":"ping"}))
        .await
        .0
        .unwrap();
}
