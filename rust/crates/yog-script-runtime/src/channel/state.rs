use std::{collections::VecDeque, num::NonZeroUsize};

use tokio::sync::Notify;
use yog_sync::{Mutex, OnceLock};

use super::{
    BoundedChannelFullMode, TryWriteError,
    pending::{Pending, PendingWrite, publish_readiness},
};
use crate::{Task, TaskCompletionSource, TaskError};

struct Queue<T> {
    items: VecDeque<T>,
    closed: bool,
    pending: Option<Box<Pending<T>>>,
}

impl<T> Queue<T> {
    fn pending(&mut self) -> &mut Pending<T> {
        self.pending.get_or_insert_with(|| Box::new(Pending::new()))
    }
}

enum Write<T> {
    Accepted,
    Full(T),
    Closed(T),
    Pending(Task<()>),
}

pub(super) enum Read<T> {
    Item(T),
    Empty,
    Closed,
    Pending(Task<T>),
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
                pending: None,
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
        match self.write::<false>(item) {
            Write::Accepted => Ok(()),
            Write::Full(item) => Err(TryWriteError::Full(item)),
            Write::Closed(item) => Err(TryWriteError::Closed(item)),
            Write::Pending(_) => unreachable!("immediate write cannot register"),
        }
    }

    pub(super) fn write_task(&self, item: T) -> Task<()> {
        match self.write::<true>(item) {
            Write::Accepted => Task::from_result(()),
            Write::Closed(_) => Task::from_error(TaskError::fault("the channel is completed")),
            Write::Pending(task) => task,
            Write::Full(_) => unreachable!("deferred write registers when full"),
        }
    }

    /// All forms use the same admission decision. Only an independently
    /// observable blocked write records an item and completion authority.
    fn write<const REGISTER: bool>(&self, item: T) -> Write<T> {
        let (wake, discarded, direct, readers) = {
            let mut queue = self.queue.lock();
            if queue.closed {
                return Write::Closed(item);
            }
            let discarded = if self.full(queue.items.len()) {
                match self.mode {
                    BoundedChannelFullMode::Wait => {
                        return if REGISTER {
                            Write::Pending(queue.pending().write(item))
                        } else {
                            Write::Full(item)
                        };
                    }
                    BoundedChannelFullMode::DropWrite => {
                        drop(queue);
                        drop(item);
                        return Write::Accepted;
                    }
                    BoundedChannelFullMode::DropNewest => queue.items.pop_back(),
                    BoundedChannelFullMode::DropOldest => queue.items.pop_front(),
                }
            } else {
                None
            };
            let wake = queue.items.is_empty();
            // The common fused route has never registered an operation
            // authority. Publish the accepted item without touching the
            // deferred-path payload or constructing a waiter batch.
            if queue.pending.is_none() {
                queue.items.push_back(item);
                drop(queue);
                if wake {
                    self.readable.notify_waiters();
                }
                drop(discarded);
                return Write::Accepted;
            }
            let reader = if wake {
                queue
                    .pending
                    .as_mut()
                    .and_then(|pending| pending.readers.pop_front())
            } else {
                None
            };
            let direct = if let Some(reader) = reader {
                Some((reader, item))
            } else {
                queue.items.push_back(item);
                None
            };
            let readers = queue
                .pending
                .as_mut()
                .map_or_else(Vec::new, |pending| std::mem::take(&mut pending.readiness));
            (wake, discarded, direct, readers)
        };
        // Publish after unlocking. Readiness observes admission even if
        // another reader has already taken the value.
        if wake {
            self.readable.notify_waiters();
        }
        if let Some((reader, item)) = direct {
            reader.finish(Ok(yog_sync::Arc::new(item)));
        }
        publish_readiness(readers, true);
        drop(discarded);
        Write::Accepted
    }

    pub(super) fn read(&self) -> Read<T> {
        self.receive::<false>()
    }

    pub(super) fn read_task(&self) -> Task<T> {
        match self.receive::<true>() {
            Read::Item(item) => Task::from_result(item),
            Read::Closed => Task::from_error(TaskError::fault("the channel is completed and read")),
            Read::Pending(task) => task,
            Read::Empty => unreachable!("deferred read registers when empty"),
        }
    }

    fn receive<const REGISTER: bool>(&self) -> Read<T> {
        let (value, wake, drained, admitted) = {
            let mut queue = self.queue.lock();
            let was_full = self.full(queue.items.len());
            let Some(item) = queue.items.pop_front() else {
                return if queue.closed {
                    Read::Closed
                } else if REGISTER {
                    Read::Pending(queue.pending().read())
                } else {
                    Read::Empty
                };
            };
            // A previously registered blocked write claims the newly free
            // capacity in this same transition, before another write or
            // Complete can acquire the queue lock.
            let admitted = if queue.closed {
                None
            } else {
                queue
                    .pending
                    .as_mut()
                    .and_then(|pending| pending.writers.pop_front())
                    .map(|PendingWrite { item, done }| {
                        queue.items.push_back(item);
                        done
                    })
            };
            let wake = was_full && admitted.is_none();
            (item, wake, queue.closed && queue.items.is_empty(), admitted)
        };
        if wake {
            self.writable.notify_waiters();
        }
        if let Some(done) = admitted {
            done.finish(Ok(yog_sync::Arc::new(())));
        }
        if drained {
            self.complete_if_observed();
        }
        Read::Item(value)
    }

    pub(super) fn wait_to_read_task(&self) -> Task<bool> {
        let mut queue = self.queue.lock();
        if !queue.items.is_empty() || queue.closed {
            let readable = !queue.items.is_empty();
            drop(queue);
            Task::from_result(readable)
        } else {
            queue.pending().wait_to_read()
        }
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
        let (drained, pending) = {
            let mut queue = self.queue.lock();
            if queue.closed {
                return false;
            }
            queue.closed = true;
            (queue.items.is_empty(), queue.pending.take())
        };
        self.writable.notify_waiters();
        self.readable.notify_waiters();
        if let Some(pending) = pending {
            pending.close(!drained);
        }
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
        assert!(state.queue.lock().pending.is_none());
        let task = state.completion();
        assert!(task.is_completed_successfully());
        assert!(state.completion.get().is_some());
    }
}
