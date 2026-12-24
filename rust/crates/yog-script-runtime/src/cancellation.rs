//! Context-style cancellation backed by the same repeatable task completion
//! signals as the state-machine runtime, with no background forwarding tasks.

use std::{
    collections::HashSet,
    future::{Future, pending, poll_fn},
    pin::Pin,
    task::Poll,
    time::Duration,
};

use crate::{Scheduler, Task, TaskCompletionSource, TaskError, deadline::Deadline};
use yog_sync::{Arc, Mutex};

enum DeadlineSlot {
    Open(Option<Deadline>),
    Closed,
}

/// Owns the cancellation lifetime. Cancelling or dropping the source wakes
/// every token without needing a new thread or timer.
pub struct CancellationSource {
    source: TaskCompletionSource<()>,
    token: CancellationToken,
    deadline: Mutex<DeadlineSlot>,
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
        Self {
            source,
            token,
            deadline: Mutex::new(DeadlineSlot::Open(None)),
        }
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
        let previous = {
            let mut slot = self.deadline.lock();
            std::mem::replace(&mut *slot, DeadlineSlot::Closed)
        };
        drop(previous);
        // No deadline lock held while waking observers.
        self.source.try_cancel();
    }

    /// Replace the source's deadline on the supplied host scheduler.
    /// No worker waits or forwards cancellation; only a timer registration
    /// and one suspended frame exist while a deadline is armed.
    ///
    /// # Errors
    /// The scheduler lacks the timer driver or the duration is not representable.
    pub fn cancel_after(&self, scheduler: &Scheduler, duration: Duration) -> Result<(), TaskError> {
        if self.is_cancelled() {
            return Ok(());
        }
        // Validate the new timer before disarming the old one.
        let sleep = scheduler.deadline_timer(duration)?;
        let mut slot = self.deadline.lock();
        if self.is_cancelled() {
            return Ok(());
        }
        let DeadlineSlot::Open(current) = &mut *slot else {
            return Ok(());
        };
        if let Some(previous) = current.take()
            && !previous.revoke()
        {
            // The old timer already owns cancellation.
            *slot = DeadlineSlot::Closed;
            return Ok(());
        }
        *current = Some(Deadline::new(
            scheduler,
            sleep,
            self.token(),
            self.source.task(),
        ));
        Ok(())
    }

    /// Disarm a pending deadline without cancelling the token. If the
    /// deadline already won, its cancellation is not rolled back.
    pub fn clear_deadline(&self) {
        let mut slot = self.deadline.lock();
        if let DeadlineSlot::Open(current) = &mut *slot
            && let Some(previous) = current.take()
            && !previous.revoke()
        {
            *slot = DeadlineSlot::Closed;
        }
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
