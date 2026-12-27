//! Deferred, independently observable operations. An authority belongs to
//! the channel, not to an observer or a scheduler worker.

use std::collections::VecDeque;

use super::cancellation::Registration;
use crate::{Task, TaskCompletionSource, TaskError, TaskOutcome, publication::Publication};
use yog_sync::Arc;

pub(super) struct PendingWrite<T> {
    pub item: T,
    pub done: PendingOperation<T, ()>,
}

pub(super) struct Pending<T> {
    pub readers: VecDeque<PendingOperation<T, T>>,
    pub writers: VecDeque<PendingWrite<T>>,
    pub readiness: Vec<PendingOperation<T, bool>>,
}

impl<T> Pending<T> {
    pub fn new() -> Self {
        Self {
            readers: VecDeque::new(),
            writers: VecDeque::new(),
            readiness: Vec::new(),
        }
    }

    pub fn read(&mut self, registration: Option<Arc<Registration<T>>>) -> Task<T> {
        let (operation, task) = PendingOperation::new(registration);
        self.readers.push_back(operation);
        task
    }

    pub fn write(&mut self, item: T, registration: Option<Arc<Registration<T>>>) -> Task<()> {
        let (done, task) = PendingOperation::new(registration);
        self.writers.push_back(PendingWrite { item, done });
        task
    }

    pub fn wait_to_read(&mut self, registration: Option<Arc<Registration<T>>>) -> Task<bool> {
        let (operation, task) = PendingOperation::new(registration);
        self.readiness.push(operation);
        task
    }

    pub fn close(self, readable: bool, publication: &mut Publication) {
        for PendingWrite { item, done } in self.writers {
            // Dropping a rejected user value and settling its producer are
            // different steps. Both must occur even when the first panics.
            publication.run(|| drop(item));
            publication.run(|| done.finish(Err(TaskError::fault("the channel is completed"))));
        }
        for reader in self.readers {
            publication
                .run(|| reader.finish(Err(TaskError::fault("the channel is completed and read"))));
        }
        publish_readiness(self.readiness, readable, publication);
    }
}

/// One queue-owned completion and its optional detachable token observation.
/// Settling any outcome consumes the original authority outside the gate.
pub(super) struct PendingOperation<T, R> {
    source: TaskCompletionSource<R>,
    registration: Option<Arc<Registration<T>>>,
}

impl<T, R> PendingOperation<T, R> {
    fn new(registration: Option<Arc<Registration<T>>>) -> (Self, Task<R>) {
        let source = TaskCompletionSource::new();
        let task = source.task();
        (
            Self {
                source,
                registration,
            },
            task,
        )
    }

    pub fn matches(&self, registration: &Arc<Registration<T>>) -> bool {
        self.registration
            .as_ref()
            .is_some_and(|entry| Arc::ptr_eq(entry, registration))
    }

    pub fn finish(self, outcome: TaskOutcome<R>) {
        if let Some(registration) = self.registration {
            registration.detach();
        }
        self.source.finish(outcome);
    }
}

pub(super) fn publish_readiness<T>(
    waiters: Vec<PendingOperation<T, bool>>,
    ready: bool,
    publication: &mut Publication,
) {
    if waiters.is_empty() {
        return;
    }
    let outcome = Arc::new(ready);
    for waiter in waiters {
        publication.run(|| waiter.finish(Ok(Arc::clone(&outcome))));
    }
}
