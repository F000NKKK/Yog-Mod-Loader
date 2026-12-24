//! A context-style cooperative cancellation signal. A source can be shared
//! explicitly, and its tokens can be observed independently without blocking.

use crate::{Task, TaskCompletionSource};

/// Owns the cancellation lifetime. Cancelling or dropping the source wakes
/// every token without needing a new thread or timer.
#[derive(Default)]
pub struct CancellationSource {
    source: TaskCompletionSource<()>,
}

impl CancellationSource {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn token(&self) -> CancellationToken {
        CancellationToken {
            signal: self.source.task(),
        }
    }

    pub fn cancel(&self) {
        self.source.try_set_result(());
    }
}

impl Drop for CancellationSource {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// A clonable read-only signal that cannot cancel other work on its own.
#[derive(Clone)]
pub struct CancellationToken {
    signal: Task<()>,
}

impl CancellationToken {
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.signal.is_completed()
    }

    /// Suspend until cancellation without blocking a worker.
    pub async fn cancelled(&self) {
        let _ = self.signal.observe().await;
    }
}
