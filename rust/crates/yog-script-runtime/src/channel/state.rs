use std::{collections::VecDeque, num::NonZeroUsize};

use tokio::sync::Notify;
use yog_sync::{Arc, Mutex, OnceLock};

use super::{
    BoundedChannelFullMode, TryWriteError,
    cancellation::{Kind, Registration},
    pending::{Pending, PendingWrite, publish_readiness},
};
use crate::{CancellationToken, Task, TaskCompletionSource, TaskError, publication::Publication};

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
    Pending(Task<()>, Option<Arc<Registration<T>>>),
    Cancelled(T),
}

pub(super) enum Read<T> {
    Item(T),
    Empty,
    Closed,
    Pending(Task<T>, Option<Arc<Registration<T>>>),
    Cancelled,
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
        match self.write::<false>(item, None) {
            Write::Accepted => Ok(()),
            Write::Full(item) => Err(TryWriteError::Full(item)),
            Write::Closed(item) => Err(TryWriteError::Closed(item)),
            Write::Pending(..) | Write::Cancelled(_) => {
                unreachable!("immediate write cannot register")
            }
        }
    }

    pub(super) fn write_task(&self, item: T) -> Task<()> {
        match self.write::<true>(item, None) {
            Write::Accepted => Task::from_result(()),
            Write::Closed(_) => Task::from_error(TaskError::fault("the channel is completed")),
            Write::Pending(task, None) => task,
            Write::Full(_) | Write::Pending(_, Some(_)) | Write::Cancelled(_) => {
                unreachable!("plain deferred write registers when full")
            }
        }
    }

    pub(super) fn write_task_cancellable(
        self: &Arc<Self>,
        item: T,
        token: &CancellationToken,
    ) -> Task<()>
    where
        T: Send + Sync + 'static,
    {
        if !token.can_be_cancelled() {
            return self.write_task(item);
        }
        match self.write::<true>(item, Some((self, token))) {
            Write::Accepted => Task::from_result(()),
            Write::Closed(_) => Task::from_error(TaskError::fault("the channel is completed")),
            Write::Cancelled(_) => Task::from_error(TaskError::Cancelled),
            Write::Pending(task, Some(registration)) => {
                registration.register();
                task
            }
            Write::Pending(_, None) | Write::Full(_) => {
                unreachable!("cancellable write registers when full")
            }
        }
    }

    /// All forms use the same admission decision. Only an independently
    /// observable blocked write records an item and completion authority.
    fn write<const REGISTER: bool>(
        &self,
        item: T,
        cancellation: Option<(&Arc<Self>, &CancellationToken)>,
    ) -> Write<T> {
        let (wake, discarded, direct, readers) = {
            let mut queue = self.queue.lock();
            if cancellation.is_some_and(|(_, token)| token.is_cancelled()) {
                return Write::Cancelled(item);
            }
            if queue.closed {
                return Write::Closed(item);
            }
            let discarded = if self.full(queue.items.len()) {
                match self.mode {
                    BoundedChannelFullMode::Wait => {
                        return if REGISTER {
                            let registration = cancellation
                                .map(|(state, token)| Registration::new(state, Kind::Write, token));
                            Write::Pending(
                                queue.pending().write(item, registration.clone()),
                                registration,
                            )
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
        let mut publication = Publication::default();
        if wake {
            publication.run(|| self.readable.notify_waiters());
        }
        if let Some((reader, item)) = direct {
            publication.run(|| reader.finish(Ok(yog_sync::Arc::new(item))));
        }
        publish_readiness(readers, true, &mut publication);
        publication.run(|| drop(discarded));
        publication.finish();
        Write::Accepted
    }

    pub(super) fn read(&self) -> Read<T> {
        self.receive::<false>(None)
    }

    pub(super) fn read_task(&self) -> Task<T> {
        match self.receive::<true>(None) {
            Read::Item(item) => Task::from_result(item),
            Read::Closed => Task::from_error(TaskError::fault("the channel is completed and read")),
            Read::Pending(task, None) => task,
            Read::Pending(_, Some(_)) | Read::Cancelled | Read::Empty => {
                unreachable!("plain deferred read registers when empty")
            }
        }
    }

    fn receive<const REGISTER: bool>(
        &self,
        cancellation: Option<(&Arc<Self>, &CancellationToken)>,
    ) -> Read<T> {
        let (value, wake, drained, admitted) = {
            let mut queue = self.queue.lock();
            if cancellation.is_some_and(|(_, token)| token.is_cancelled()) {
                return Read::Cancelled;
            }
            let was_full = self.full(queue.items.len());
            let Some(item) = queue.items.pop_front() else {
                return if queue.closed {
                    Read::Closed
                } else if REGISTER {
                    let registration = cancellation
                        .map(|(state, token)| Registration::new(state, Kind::Read, token));
                    Read::Pending(queue.pending().read(registration.clone()), registration)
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
        if drained && wake {
            // Last buffered item on a closed channel: a readiness callback
            // cannot prevent publication of the independently observed drain.
            let mut publication = Publication::default();
            publication.run(|| self.writable.notify_waiters());
            publication.run(|| self.complete_if_observed());
            publication.finish();
        } else {
            if wake {
                self.writable.notify_waiters();
            }
            if let Some(done) = admitted {
                done.finish(Ok(yog_sync::Arc::new(())));
            }
            if drained {
                self.complete_if_observed();
            }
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
            queue.pending().wait_to_read(None)
        }
    }

    pub(super) fn read_task_cancellable(self: &Arc<Self>, token: &CancellationToken) -> Task<T>
    where
        T: Send + Sync + 'static,
    {
        if !token.can_be_cancelled() {
            return self.read_task();
        }
        match self.receive::<true>(Some((self, token))) {
            Read::Item(item) => Task::from_result(item),
            Read::Closed => Task::from_error(TaskError::fault("the channel is completed and read")),
            Read::Cancelled => Task::from_error(TaskError::Cancelled),
            Read::Pending(task, Some(registration)) => {
                registration.register();
                task
            }
            Read::Pending(_, None) | Read::Empty => {
                unreachable!("cancellable receive registers when empty")
            }
        }
    }

    pub(super) fn wait_to_read_task_cancellable(
        self: &Arc<Self>,
        token: &CancellationToken,
    ) -> Task<bool>
    where
        T: Send + Sync + 'static,
    {
        if !token.can_be_cancelled() {
            return self.wait_to_read_task();
        }
        let (registration, task) = {
            let mut queue = self.queue.lock();
            if token.is_cancelled() {
                return Task::from_error(TaskError::Cancelled);
            }
            if !queue.items.is_empty() || queue.closed {
                let ready = !queue.items.is_empty();
                drop(queue);
                return Task::from_result(ready);
            }
            let registration = Registration::new(self, Kind::Ready, token);
            let task = queue
                .pending()
                .wait_to_read(Some(Arc::clone(&registration)));
            (registration, task)
        };
        registration.register();
        task
    }

    /// Compete under the same queue gate as direct delivery and closure.
    /// Once detached into a writer's batch, cancellation cannot revoke it.
    pub(super) fn cancel_pending(&self, registration: &Arc<Registration<T>>) {
        match registration.kind {
            Kind::Write => {
                let removed = {
                    let mut queue = self.queue.lock();
                    queue.pending.as_mut().and_then(|pending| {
                        let position = pending
                            .writers
                            .iter()
                            .position(|op| op.done.matches(registration))?;
                        pending.writers.remove(position)
                    })
                };
                if let Some(PendingWrite { item, done }) = removed {
                    let mut publication = Publication::default();
                    publication.run(|| drop(item));
                    publication.run(|| done.finish(Err(TaskError::Cancelled)));
                    publication.finish();
                }
            }
            Kind::Read => {
                let removed = {
                    let mut queue = self.queue.lock();
                    queue.pending.as_mut().and_then(|pending| {
                        let position = pending
                            .readers
                            .iter()
                            .position(|op| op.matches(registration))?;
                        pending.readers.remove(position)
                    })
                };
                if let Some(operation) = removed {
                    operation.finish(Err(TaskError::Cancelled));
                }
            }
            Kind::Ready => {
                let removed = {
                    let mut queue = self.queue.lock();
                    queue.pending.as_mut().and_then(|pending| {
                        let position = pending
                            .readiness
                            .iter()
                            .position(|op| op.matches(registration))?;
                        Some(pending.readiness.remove(position))
                    })
                };
                if let Some(operation) = removed {
                    operation.finish(Err(TaskError::Cancelled));
                }
            }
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
        let mut publication = Publication::default();
        publication.run(|| self.writable.notify_waiters());
        publication.run(|| self.readable.notify_waiters());
        if let Some(pending) = pending {
            pending.close(!drained, &mut publication);
        }
        if drained {
            publication.run(|| self.complete_if_observed());
        }
        publication.finish();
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
    fn cancellable_receive_releases_observers_on_each_terminal_path() {
        let channel = super::super::Channel::<i32>::unbounded();
        let reader = channel.reader();
        let writer = channel.writer();
        let first = crate::CancellationSource::new();
        let second = crate::CancellationSource::new();
        let linked = crate::CancellationSource::linked(&[first.token(), second.token()]);
        let token = linked.token();
        let read = reader.read_task_cancellable(&token);
        let ready = reader.wait_to_read_task_cancellable(&token);
        for signal in token.signals() {
            assert_eq!(signal.observer_count(), 2);
        }
        writer.try_write(4).unwrap();
        assert!(read.is_completed_successfully() && ready.is_completed_successfully());
        for signal in token.signals() {
            assert_eq!(signal.observer_count(), 0);
        }
        let read = reader.read_task_cancellable(&token);
        let ready = reader.wait_to_read_task_cancellable(&token);
        second.cancel();
        assert!(read.is_cancelled() && ready.is_cancelled());
        for signal in token.signals() {
            assert_eq!(signal.observer_count(), 0);
        }

        let source = crate::CancellationSource::new();
        let token = source.token();
        let read = reader.read_task_cancellable(&token);
        let ready = reader.wait_to_read_task_cancellable(&token);
        writer.complete();
        assert!(read.is_faulted() && ready.is_completed_successfully());
        assert_eq!(token.signals()[0].observer_count(), 0);

        let other = super::super::Channel::<i32>::unbounded();
        let _read = other.reader().read_task_cancellable(&token);
        let _ready = other.reader().wait_to_read_task_cancellable(&token);
        assert_eq!(token.signals()[0].observer_count(), 2);
        drop(other);
        assert_eq!(token.signals()[0].observer_count(), 0);
    }

    #[test]
    fn cancellable_writer_releases_observers_on_each_terminal_path() {
        let channel =
            super::super::Channel::<i32>::bounded(NonZeroUsize::MIN, BoundedChannelFullMode::Wait);
        let writer = channel.writer();
        let reader = channel.reader();
        let first = crate::CancellationSource::new();
        let second = crate::CancellationSource::new();
        let linked = crate::CancellationSource::linked(&[first.token(), second.token()]);
        let token = linked.token();
        writer.try_write(1).unwrap();
        let task = writer.write_task_cancellable(2, &token);
        for signal in token.signals() {
            assert_eq!(signal.observer_count(), 1);
        }
        assert_eq!(reader.try_read(), Some(1));
        assert!(task.is_completed_successfully());
        for signal in token.signals() {
            assert_eq!(signal.observer_count(), 0);
        }
        let task = writer.write_task_cancellable(3, &token);
        second.cancel();
        assert!(task.is_cancelled());
        for signal in token.signals() {
            assert_eq!(signal.observer_count(), 0);
        }
        assert_eq!(reader.try_read(), Some(2));

        let source = crate::CancellationSource::new();
        let token = source.token();
        writer.try_write(4).unwrap();
        let task = writer.write_task_cancellable(5, &token);
        writer.complete();
        assert!(task.is_faulted());
        assert_eq!(token.signals()[0].observer_count(), 0);
        let other =
            super::super::Channel::<i32>::bounded(NonZeroUsize::MIN, BoundedChannelFullMode::Wait);
        other.writer().try_write(6).unwrap();
        let _task = other.writer().write_task_cancellable(7, &token);
        assert_eq!(token.signals()[0].observer_count(), 1);
        drop(other);
        assert_eq!(token.signals()[0].observer_count(), 0);
    }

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
