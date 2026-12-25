//! Deferred, independently observable operations. An authority belongs to
//! the channel, not to an observer or a scheduler worker.

use std::collections::VecDeque;

use crate::{Task, TaskCompletionSource, TaskError};
use yog_sync::Arc;

pub(super) struct PendingWrite<T> {
    pub item: T,
    pub done: TaskCompletionSource<()>,
}

pub(super) struct Pending<T> {
    pub readers: VecDeque<TaskCompletionSource<T>>,
    pub writers: VecDeque<PendingWrite<T>>,
    pub readiness: Vec<TaskCompletionSource<bool>>,
}

impl<T> Pending<T> {
    pub fn new() -> Self {
        Self {
            readers: VecDeque::new(),
            writers: VecDeque::new(),
            readiness: Vec::new(),
        }
    }

    pub fn read(&mut self) -> Task<T> {
        let source = TaskCompletionSource::new();
        let task = source.task();
        self.readers.push_back(source);
        task
    }

    pub fn write(&mut self, item: T) -> Task<()> {
        let done = TaskCompletionSource::new();
        let task = done.task();
        self.writers.push_back(PendingWrite { item, done });
        task
    }

    pub fn wait_to_read(&mut self) -> Task<bool> {
        let source = TaskCompletionSource::new();
        let task = source.task();
        self.readiness.push(source);
        task
    }

    pub fn close(self, readable: bool) {
        for PendingWrite { item, done } in self.writers {
            drop(item);
            done.finish(Err(TaskError::fault("the channel is completed")));
        }
        for reader in self.readers {
            reader.finish(Err(TaskError::fault("the channel is completed and read")));
        }
        publish_readiness(self.readiness, readable);
    }
}

pub(super) fn publish_readiness(waiters: Vec<TaskCompletionSource<bool>>, ready: bool) {
    if waiters.is_empty() {
        return;
    }
    let outcome = Arc::new(ready);
    for waiter in waiters {
        waiter.finish(Ok(Arc::clone(&outcome)));
    }
}
