//! Private, asynchronous local channels shared by Yog services.
//! Linux/macOS use owner-only Unix sockets; Windows uses a local named pipe
//! restricted to the current user's security identifier.
use std::io;
use tokio::io::{AsyncRead, AsyncWrite};

/// A bidirectional connection that can be used by any framed protocol.
pub trait Channel: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Channel for T {}

/// A platform-independent, owned stream.
pub type Connection = Box<dyn Channel>;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

/// A private local listener. Dropping it releases its own endpoint.
pub struct Listener(platform::Listener);

impl Listener {
    /// Bind an absolute socket path (Unix) or local Yog pipe name (Windows).
    /// Existing endpoints are never replaced.
    pub fn bind(endpoint: &str) -> io::Result<Self> {
        platform::Listener::bind(endpoint).map(Self)
    }

    /// Accept a local connection with the platform's same-user restrictions.
    pub async fn accept(&mut self) -> io::Result<Connection> {
        self.0.accept().await
    }
}

/// Connect to a local service.
pub async fn connect(endpoint: &str) -> io::Result<Connection> {
    platform::connect(endpoint).await
}

/// Owned process trees for cancellable worker jobs.
#[cfg(feature = "process")]
pub mod process;
