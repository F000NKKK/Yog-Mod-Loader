//! Context-style cancellation backed by the same repeatable task completion
//! signals as the state-machine runtime, with no background forwarding tasks.

use std::{
    collections::HashSet,
    future::{Future, pending, poll_fn},
    pin::Pin,
    task::Poll,
};

use crate::{Task, TaskCompletionSource, TaskError};
use yog_sync::Arc;

/// Owns the cancellation lifetime. Cancelling or dropping the source wakes
/// every token without needing a new thread or timer.
pub struct CancellationSource {
    source: TaskCompletionSource<()>,
    token: CancellationToken,
}

/// The standard-library name of the native cancellation authority.
pub type CancellationTokenSource = CancellationSource;

impl Default for CancellationSource {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationSource {
    #[must_use]
    pub fn new() -> Self {
        let source = TaskCompletionSource::new();
        let token = CancellationToken(Signal::Single(source.task()));
        Self { source, token }
    }

    /// Cancel when any parent or this source is cancelled. Flatten shared
    /// ancestry once at construction; no recursive wake forwarding, worker
    /// task, timer or subscription kept alive by a parent.
    #[must_use]
    pub fn linked(parents: &[CancellationToken]) -> Self {
        let mut linked = Self::new();
        if parents.iter().all(|parent| !parent.can_be_cancelled()) {
            return linked;
        }
        let mut seen = HashSet::new();
        let mut signals = vec![linked.source.task()];
        for parent in parents {
            for signal in parent.signals() {
                if seen.insert(signal.pending_identity()) {
                    signals.push(signal.clone());
                }
            }
        }
        if signals.len() > 1 {
            linked.token = CancellationToken(Signal::Linked(signals.into()));
        }
        linked
    }

    #[must_use]
    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    pub fn cancel(&self) {
        self.source.try_cancel();
    }
}

impl Drop for CancellationSource {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Clone, Default)]
enum Signal {
    #[default]
    None,
    Single(Task<()>),
    Linked(Arc<[Task<()>]>),
}

/// A clonable read-only signal that cannot cancel other work on its own.
/// A default token has no allocated completion and never cancels.
#[derive(Clone, Default)]
pub struct CancellationToken(Signal);

impl CancellationToken {
    #[must_use]
    pub const fn none() -> Self {
        Self(Signal::None)
    }

    fn signals(&self) -> &[Task<()>] {
        match &self.0 {
            Signal::None => &[],
            Signal::Single(signal) => std::slice::from_ref(signal),
            Signal::Linked(signals) => signals,
        }
    }

    #[must_use]
    pub fn can_be_cancelled(&self) -> bool {
        !matches!(self.0, Signal::None)
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.signals().iter().any(Task::is_completed)
    }

    /// # Errors
    /// The source or one of its parent contexts has cancelled.
    pub fn throw_if_cancellation_requested(&self) -> Result<(), TaskError> {
        if self.is_cancelled() {
            Err(TaskError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Suspend until cancellation without blocking a worker. Dropping this
    /// observer unregisters all its wakers, including those on parent signals.
    pub async fn cancelled(&self) {
        match &self.0 {
            Signal::None => pending().await,
            Signal::Single(signal) => {
                let _ = signal.observe().await;
            }
            Signal::Linked(signals) => {
                let mut observers: Vec<_> = signals.iter().map(Task::observe).collect();
                poll_fn(|cx| {
                    for observer in &mut observers {
                        if Pin::new(observer).poll(cx).is_ready() {
                            return Poll::Ready(());
                        }
                    }
                    Poll::Pending
                })
                .await;
            }
        }
    }

    /// Fused cancellation selection for an enclosing compiled frame. A None
    /// token takes the direct path, without registering or polling a signal.
    /// Cancellation wins if both branches are ready in the same poll. The
    /// supplied operation must be safe to drop at a suspension point; this
    /// selection does not roll back side effects or cancel shared producers.
    ///
    /// # Errors
    /// Cancellation or the underlying operation's error.
    pub async fn race<T, F>(&self, future: F) -> Result<T, TaskError>
    where
        F: Future<Output = Result<T, TaskError>>,
    {
        if !self.can_be_cancelled() {
            return future.await;
        }
        tokio::select! {
            biased;
            _ = self.cancelled() => Err(TaskError::Cancelled),
            value = future => value,
        }
    }
}
