use crate::Connection;
use std::{
    io,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
};
use tokio::net::{UnixListener, UnixStream};

pub(super) struct Listener {
    inner: UnixListener,
    path: PathBuf,
    dev: u64,
    ino: u64,
}

fn private_parent(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("worker socket needs a private directory"))?;
    let metadata = std::fs::symlink_metadata(parent)?;
    // SAFETY: geteuid has no arguments.
    let uid = unsafe { libc::geteuid() };
    if !path.is_absolute()
        || !metadata.is_dir()
        || metadata.uid() != uid
        || metadata.mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "worker socket requires an absolute, owner-only directory",
        ));
    }
    Ok(())
}

fn same_user(stream: &UnixStream) -> io::Result<()> {
    // SAFETY: geteuid has no arguments.
    if stream.peer_cred()?.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "worker peer is not the current user",
        ));
    }
    Ok(())
}

impl Listener {
    pub(super) fn bind(endpoint: &str) -> io::Result<Self> {
        let path = PathBuf::from(endpoint);
        private_parent(&path)?;
        let inner = UnixListener::bind(&path)?;
        let metadata = std::fs::symlink_metadata(&path)?;
        Ok(Self {
            inner,
            path,
            dev: metadata.dev(),
            ino: metadata.ino(),
        })
    }

    pub(super) async fn accept(&mut self) -> io::Result<Connection> {
        loop {
            let (stream, _) = self.inner.accept().await?;
            match same_user(&stream) {
                Ok(()) => return Ok(Box::new(stream)),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Ok(metadata) = std::fs::symlink_metadata(&self.path)
            && metadata.file_type().is_socket()
            && metadata.dev() == self.dev
            && metadata.ino() == self.ino
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(super) async fn connect(endpoint: &str) -> io::Result<Connection> {
    let path = Path::new(endpoint);
    private_parent(path)?;
    let stream = UnixStream::connect(path).await?;
    same_user(&stream)?;
    Ok(Box::new(stream))
}
