use std::{collections::VecDeque, num::NonZeroUsize};

use tokio::sync::Notify;
use yog_sync::{Mutex, OnceLock};

use super::{BoundedChannelFullMode, TryWriteError};
use crate::{Task, TaskCompletionSource};

struct Queue<T> {
    items: VecDeque<T>,
    closed: bool,
}

pub(super) enum Read<T> {
    Item(T),
    Empty,
    Closed,
}

/// One shared admission/queue lock. User values and wakeups never run under it.
pub(super) struct ChannelState<T> {
    queue: Mutex<Queue<T>>,
    capacity: Option<NonZeroUsize>,
    mode: BoundedChannelFullMode,
    pub(super) readable: Notify,
    pub(super) writable: Notify,
    completion: OnceLock<TaskCompletionSource<()>>,
}

impl<T> ChannelState<T> {
    pub(super) fn new(capacity: Option<NonZeroUsize>, mode: BoundedChannelFullMode) -> Self {
        Self {
            queue: Mutex::new(Queue {
                items: VecDeque::new(),
                closed: false,
            }),
            capacity,
            mode,
            readable: Notify::new(),
            writable: Notify::new(),
            completion: OnceLock::new(),
        }
    }

    fn full(&self, len: usize) -> bool {
        self.capacity.is_some_and(|capacity| len >= capacity.get())
    }

    pub(super) fn try_write(&self, item: T) -> Result<(), TryWriteError<T>> {
        let (wake, discarded) = {
            let mut queue = self.queue.lock();
            if queue.closed {
                return Err(TryWriteError::Closed(item));
            }
            let discarded = if self.full(queue.items.len()) {
                match self.mode {
                    BoundedChannelFullMode::Wait => return Err(TryWriteError::Full(item)),
                    BoundedChannelFullMode::DropWrite => {
                        drop(queue);
                        drop(item);
                        return Ok(());
                    }
                    BoundedChannelFullMode::DropNewest => queue.items.pop_back(),
                    BoundedChannelFullMode::DropOldest => queue.items.pop_front(),
                }
            } else {
                None
            };
            let wake = queue.items.is_empty();
            queue.items.push_back(item);
            (wake, discarded)
        };
        if wake {
            self.readable.notify_waiters();
        }
        drop(discarded);
        Ok(())
    }

    pub(super) fn read(&self) -> Read<T> {
        let (value, wake, drained) = {
            let mut queue = self.queue.lock();
            let wake = self.full(queue.items.len());
            let Some(item) = queue.items.pop_front() else {
                return if queue.closed {
                    Read::Closed
                } else {
                    Read::Empty
                };
            };
            (item, wake, queue.closed && queue.items.is_empty())
        };
        if wake {
            self.writable.notify_waiters();
        }
        if drained {
            self.complete_if_observed();
        }
        Read::Item(value)
    }

    /// The readiness condition and closure are observed together.
    pub(super) fn ready(&self) -> Option<bool> {
        let queue = self.queue.lock();
        if !queue.items.is_empty() {
            Some(true)
        } else if queue.closed {
            Some(false)
        } else {
            None
        }
    }

    pub(super) fn count(&self) -> usize {
        self.queue.lock().items.len()
    }

    pub(super) fn complete(&self) -> bool {
        let drained = {
            let mut queue = self.queue.lock();
            if queue.closed {
                return false;
            }
            queue.closed = true;
            queue.items.is_empty()
        };
        self.writable.notify_waiters();
        self.readable.notify_waiters();
        if drained {
            self.complete_if_observed();
        }
        true
    }

    fn complete_if_observed(&self) {
        if let Some(completion) = self.completion.get() {
            completion.try_set_result(());
        }
    }

    pub(super) fn completion(&self) -> Task<()> {
        // Publish the authority before examining closure. If a drain raced
        // before publication, this check settles it; a later drain sees the
        // published authority. No task or callback runs under the queue lock.
        let completion = self.completion.get_or_init(TaskCompletionSource::new);
        let task = completion.task();
        if !task.is_completed() && self.ready() == Some(false) {
            completion.try_set_result(());
        }
        task
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_state_is_not_allocated_without_an_observer() {
        let state = ChannelState::new(None, BoundedChannelFullMode::Wait);
        assert!(state.completion.get().is_none());
        assert_eq!(state.try_write(7), Ok(()));
        assert!(state.complete());
        assert!(matches!(state.read(), Read::Item(7)));
        assert!(state.completion.get().is_none());
        let task = state.completion();
        assert!(task.is_completed_successfully());
        assert!(state.completion.get().is_some());
    }
}
