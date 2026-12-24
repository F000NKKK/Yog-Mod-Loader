use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn local_channel_round_trip_and_exclusive_listener() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    #[cfg(unix)]
    let (endpoint, dir) = {
        use std::os::unix::fs::DirBuilderExt;
        // A short absolute path avoids OS Unix-socket pathname limits.
        let dir = std::env::temp_dir().join(format!("ywc-{}-{:x}", std::process::id(), nonce));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        (dir.join("s.sock").to_str().unwrap().to_owned(), dir)
    };
    #[cfg(windows)]
    let endpoint = format!(r"\\.\pipe\yog-test-{}-{nonce:x}", std::process::id());
    let mut listener = yog_worker_channel::Listener::bind(&endpoint).expect("native local IPC");
    assert!(yog_worker_channel::Listener::bind(&endpoint).is_err());
    let endpoint_for_client = endpoint.clone();
    let client = tokio::spawn(async move {
        let mut stream = yog_worker_channel::connect(&endpoint_for_client)
            .await
            .unwrap();
        stream.write_all(b"ping").await.unwrap();
        stream.flush().await.unwrap();
        let mut reply = [0; 4];
        stream.read_exact(&mut reply).await.unwrap();
        assert_eq!(&reply, b"pong");
    });
    let mut stream = listener.accept().await.unwrap();
    let mut input = [0; 4];
    stream.read_exact(&mut input).await.unwrap();
    assert_eq!(&input, b"ping");
    stream.write_all(b"pong").await.unwrap();
    stream.flush().await.unwrap();
    client.await.unwrap();
    drop(stream);
    drop(listener);
    #[cfg(unix)]
    {
        assert!(!std::path::Path::new(&endpoint).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_public_directory_before_opening_socket() {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = std::env::temp_dir().join(format!("ywc-public-{}", std::process::id()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let addr = dir.join("s.sock");
    assert!(yog_worker_channel::Listener::bind(addr.to_str().unwrap()).is_err());
    assert!(
        yog_worker_channel::connect(addr.to_str().unwrap())
            .await
            .is_err()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[tokio::test]
async fn rejects_remote_pipe_names() {
    assert!(yog_worker_channel::Listener::bind(r"\\other\pipe\yog-test").is_err());
    assert!(
        yog_worker_channel::connect(r"\\other\pipe\yog-test")
            .await
            .is_err()
    );
}
