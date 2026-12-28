use std::{fmt, future::Future, num::NonZeroUsize};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use yog_script_runtime::{Scheduler, Task, TaskCompletionSource, TaskError};
use yog_sync::Arc;

use super::{
    LogEvent, LogTarget,
    accounting::Accounting,
    batch::ReservedEvent,
    target_guard::TargetGuard,
    worker::{Work, Worker},
};

/// Result of a nonblocking enqueue attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueWrite {
    Accepted,
    /// The newest event was discarded because all capacity is reserved.
    Full,
    /// The writer has closed or failed; no new entry was admitted.
    Closed,
}

/// Invalid queue configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueueConfigError;

impl fmt::Display for QueueConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("batch size cannot exceed logging capacity")
    }
}

impl std::error::Error for QueueConfigError {}

/// A multi-producer logging handle. Admission never waits for space or target
/// I/O. Cloning shares the same bound, worker, and terminal outcome.
pub struct QueuedLogger<E = LogEvent> {
    accounting: Arc<Accounting>,
    sender: UnboundedSender<Work<E>>,
    completion: Task<()>,
}

impl<E> Clone for QueuedLogger<E> {
    fn clone(&self) -> Self {
        Self {
            accounting: Arc::clone(&self.accounting),
            sender: self.sender.clone(),
            completion: self.completion.clone(),
        }
    }
}

impl<E: Send + 'static> QueuedLogger<E> {
    /// Start a single drain on the existing scheduler. The bound includes
    /// in-flight events. A batch never waits to fill.
    /// # Errors
    /// The batch size exceeds capacity.
    pub fn new(
        scheduler: &Scheduler,
        target: impl LogTarget<E>,
        capacity: NonZeroUsize,
        batch_size: NonZeroUsize,
    ) -> Result<Self, QueueConfigError> {
        Self::start(target, capacity, batch_size, |worker| {
            scheduler.spawn_fallible(worker.run()).task()
        })
    }

    /// Use the already-entered multi-thread Tokio runtime of an application
    /// instead of constructing a second scheduler.
    pub(crate) fn new_current(
        target: impl LogTarget<E>,
        capacity: NonZeroUsize,
        batch_size: NonZeroUsize,
    ) -> Result<Self, QueueConfigError> {
        Self::start(target, capacity, batch_size, |worker| {
            Task::start(worker.run())
        })
    }

    fn start<T: LogTarget<E>>(
        target: T,
        capacity: NonZeroUsize,
        batch_size: NonZeroUsize,
        spawn: impl FnOnce(Worker<T, E>) -> Task<()>,
    ) -> Result<Self, QueueConfigError> {
        if batch_size > capacity {
            return Err(QueueConfigError);
        }
        let (sender, receiver) = unbounded_channel();
        let accounting = Arc::new(Accounting::new(capacity));
        let guard_owner = Arc::clone(&accounting);
        let completion = spawn(Worker::new(
            target,
            Arc::clone(&accounting),
            receiver,
            batch_size,
        ))
        .with_wait_guard(move || {
            TargetGuard::new(&guard_owner)
                .active()
                .then(TargetGuard::fault)
        });
        Ok(Self {
            accounting,
            sender,
            completion,
        })
    }

    /// Accept an already formatted event or discard it.
    pub fn try_log(&self, event: E) -> QueueWrite {
        self.try_log_with(|| event)
    }

    /// Reserve capacity before formatting. The closure is never run when
    /// admission refuses the event, and is not run under a queue lock.
    pub fn try_log_with(&self, format: impl FnOnce() -> E) -> QueueWrite {
        if self.sender.is_closed() || self.accounting.is_closing() {
            return QueueWrite::Closed;
        }
        let reservation = match self.accounting.reserve() {
            Ok(reservation) => reservation,
            Err(status) => return status,
        };
        let entry = ReservedEvent {
            event: format(),
            reservation,
        };
        match self.sender.send(Work::Event(entry)) {
            Ok(()) => QueueWrite::Accepted,
            Err(_) => QueueWrite::Closed,
        }
    }

    /// Events lost only to the configured capacity.
    #[must_use]
    pub fn dropped_count(&self) -> u64 {
        self.accounting.dropped()
    }

    /// Events reserved by producers, queued, or currently at the target.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.accounting.used()
    }

    /// Observe the shared terminal writer without closing the queue.
    /// A target trying to get its own terminal task receives a faulted task.
    #[must_use]
    pub fn completion(&self) -> Task<()> {
        if TargetGuard::new(&self.accounting).active() {
            return Task::from_error(TargetGuard::fault());
        }
        self.completion.clone()
    }

    /// Inserts an ordered barrier immediately, even before the returned
    /// future is polled. Dropping an observer does not cancel the writer.
    /// A call from its own target, or polling a barrier inside that target,
    /// returns a fault instead of deadlocking the drain.
    pub fn flush(&self) -> impl Future<Output = Result<(), TaskError>> + Send + use<E> {
        let accounting = Arc::clone(&self.accounting);
        let reentrant = TargetGuard::new(&accounting).active();
        let marker = if reentrant { None } else { self.flush_marker() };
        let completion = self.completion.clone();
        async move {
            if reentrant || TargetGuard::new(&accounting).active() {
                return Err(TargetGuard::fault());
            }
            if let Some(marker) = marker
                && marker.observe().await.is_ok()
            {
                return Ok(());
            }
            // A discarded marker is not a successful write. The writer's
            // original failure/cancellation, not marker abandonment, wins.
            completion.observe().await.map(|_| ())
        }
    }

    fn flush_marker(&self) -> Option<Task<()>> {
        if self.accounting.is_closing() {
            return None;
        }
        let marker = TaskCompletionSource::new();
        let task = marker.task();
        self.sender.send(Work::Flush(marker)).ok().map(|()| task)
    }

    /// Close admission and drain accepted entries. In-flight producers may
    /// race with close; a successful send is always drained unless the
    /// worker fails. Repeated calls return the same terminal outcome.
    /// Calls from this logger's own target fault without closing admission.
    pub fn shutdown(&self) -> Task<()> {
        if TargetGuard::new(&self.accounting).active() {
            return Task::from_error(TargetGuard::fault());
        }
        if self.accounting.close() {
            // A closed receiver already has its own terminal outcome.
            drop(self.sender.send(Work::Close));
        }
        self.completion()
    }
}
