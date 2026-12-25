//! Eager FIFO semaphore admission. Queued work has the same repeatable
//! Task completion as the rest of the runtime; no executor is needed.
use std::{
    collections::VecDeque,
    future::Future,
    pin::Pin,
    task::{Context, Wake, Waker},
};

use yog_sync::{Arc, Mutex, Weak};

use crate::{CancellationToken, ScriptCompletionSource, Task, TaskError, TaskFuture};

#[derive(Clone)]
pub struct Semaphore {
    inner: Arc<Inner>,
}

struct Inner {
    maximum: i32,
    ready: Task<()>,
    state: Mutex<State>,
}

struct State {
    count: i32,
    waiting: VecDeque<Waiter>,
}

impl Semaphore {
    /// Create a semaphore with an explicit capacity.
    ///
    /// # Errors
    /// The capacity must be positive and the initial count within it.
    pub fn new(initial: i32, maximum: i32) -> Result<Self, TaskError> {
        if initial < 0 || maximum <= 0 || initial > maximum {
            return Err(TaskError::fault("invalid semaphore counts"));
        }
        Ok(Self {
            inner: Arc::new(Inner {
                maximum,
                ready: Task::from_result(()),
                state: Mutex::new(State {
                    count: initial,
                    waiting: VecDeque::new(),
                }),
            }),
        })
    }

    /// The number of available permits, not the number of queued waiters.
    #[must_use]
    pub fn current_count(&self) -> i32 {
        self.inner.state.lock().count
    }

    /// Acquire immediately or queue in admission order. Dropping an observer
    /// does not cancel the acquire, and repeated observations do not reacquire.
    pub fn wait_async(&self) -> Task<()> {
        self.reserve().unwrap_or_else(|| self.inner.ready.clone())
    }

    /// The compiler's direct await path. A ready permit needs no intermediate
    /// Task handle or reference-count traffic. Queued admission is identical
    /// to WaitAsync, including its independent producer lifetime.
    ///
    /// # Errors
    /// The observed queued acquisition failed.
    pub async fn acquire(&self) -> Result<(), TaskError> {
        if let Some(task) = self.reserve() {
            task.await?;
        }
        Ok(())
    }

    fn reserve(&self) -> Option<Task<()>> {
        let mut state = self.inner.state.lock();
        if state.count > 0 && state.waiting.is_empty() {
            state.count -= 1;
            return None;
        }
        let source = ScriptCompletionSource::new();
        let task = source.task();
        state.waiting.push_back(Waiter::Plain(source));
        Some(task)
    }

    /// Eager cancellation-aware admission. An already cancelled token never
    /// consumes a permit. Cancellation removes a pending reservation, but
    /// cannot revoke a permit whose transfer has already been selected.
    pub fn wait_async_cancellable(&self, token: &CancellationToken) -> Task<()> {
        self.reserve_cancellable(token)
            .unwrap_or_else(|| self.inner.ready.clone())
    }

    /// The fused await shares precisely the eager reservation and cancellation
    /// authority of the materialized task.
    ///
    /// # Errors
    /// Cancellation won before permit admission.
    pub async fn acquire_cancellable(&self, token: &CancellationToken) -> Result<(), TaskError> {
        if let Some(task) = self.reserve_cancellable(token) {
            task.await?;
        }
        Ok(())
    }

    fn reserve_cancellable(&self, token: &CancellationToken) -> Option<Task<()>> {
        if !token.can_be_cancelled() {
            return self.reserve();
        }
        let (entry, task) = {
            let mut state = self.inner.state.lock();
            if token.is_cancelled() {
                return Some(Task::from_error(TaskError::Cancelled));
            }
            if state.count > 0 && state.waiting.is_empty() {
                state.count -= 1;
                return None;
            }
            let source = ScriptCompletionSource::new();
            let task = source.task();
            let entry = Arc::new(CancellableWaiter {
                gate: Arc::downgrade(&self.inner),
                source,
                observers: Mutex::new(Some(CancellationObservers::new(token.signals()))),
            });
            state
                .waiting
                .push_back(Waiter::Cancellable(Arc::clone(&entry)));
            (entry, task)
        };
        // Register after publishing queue identity, and never under the
        // admission lock. A concurrent transfer can detach the entry first.
        entry.register();
        Some(task)
    }

    /// Transfer permits to queued acquisitions first, returning the old count.
    /// No user observer is woken under the admission lock.
    ///
    /// # Errors
    /// The release count must be positive and cannot exceed capacity.
    pub fn release(&self, count: i32) -> Result<i32, TaskError> {
        let (before, batch) = self.admit(count)?;
        batch.complete();
        Ok(before)
    }

    fn admit(&self, count: i32) -> Result<(i32, WakeBatch), TaskError> {
        let mut state = self.inner.state.lock();
        let before = state.count;
        if count <= 0 || count > self.inner.maximum - before {
            return Err(TaskError::fault("invalid semaphore release count"));
        }
        let mut left = count;
        let first = state.waiting.pop_front();
        let mut rest = Vec::new();
        if first.is_some() {
            left -= 1;
            while left > 0 {
                let Some(waiter) = state.waiting.pop_front() else {
                    break;
                };
                rest.push(waiter);
                left -= 1;
            }
        }
        state.count += left;
        Ok((before, WakeBatch { first, rest }))
    }
}

/// Keep the common one-permit release allocation-free. The detached batch
/// is completed outside the semaphore lock, including reentrant wakers.
struct WakeBatch {
    first: Option<Waiter>,
    rest: Vec<Waiter>,
}

impl WakeBatch {
    fn complete(self) {
        for waiter in self.first.into_iter().chain(self.rest) {
            waiter.complete();
        }
    }
}

enum Waiter {
    Plain(ScriptCompletionSource<()>),
    Cancellable(Arc<CancellableWaiter>),
}

impl Waiter {
    fn complete(self) {
        match self {
            Self::Plain(source) => {
                source.try_set_result(());
            }
            Self::Cancellable(entry) => {
                entry.detach();
                entry.source.try_set_result(());
            }
        }
    }
}

/// Cancellation is a competing admission event, not an observer racing an
/// unrelated future (which would leave a cancelled permit in the queue).
struct CancellableWaiter {
    gate: Weak<Inner>,
    source: ScriptCompletionSource<()>,
    observers: Mutex<Option<CancellationObservers>>,
}

impl CancellableWaiter {
    fn register(self: &Arc<Self>) {
        let waker = Waker::from(Arc::new(CancelWake(Arc::downgrade(self))));
        let mut cx = Context::from_waker(&waker);
        let ready = {
            let mut slot = self.observers.lock();
            slot.as_mut()
                .is_some_and(|observers| observers.ready(&mut cx))
        };
        if ready {
            self.cancel();
        }
    }

    fn detach(&self) {
        let observers = self.observers.lock().take();
        drop(observers);
    }

    fn cancel(self: &Arc<Self>) {
        let Some(gate) = self.gate.upgrade() else {
            return;
        };
        let removed = {
            let mut state = gate.state.lock();
            let position = state.waiting.iter().position(
                |waiter| matches!(waiter, Waiter::Cancellable(entry) if Arc::ptr_eq(entry, self)),
            );
            position.and_then(|index| state.waiting.remove(index))
        };
        if removed.is_some() {
            self.detach();
            self.source.try_cancel();
        }
    }
}

/// The common source has one signal. Keep its observer in the waiter's
/// existing allocation, rather than allocate a collection for every wait.
enum CancellationObservers {
    Single(TaskFuture<()>),
    Linked(Vec<TaskFuture<()>>),
}

impl CancellationObservers {
    fn new(signals: &[Task<()>]) -> Self {
        match signals {
            [signal] => Self::Single(signal.observe()),
            _ => Self::Linked(signals.iter().map(Task::observe).collect()),
        }
    }

    fn ready(&mut self, cx: &mut Context<'_>) -> bool {
        match self {
            Self::Single(observer) => Pin::new(observer).poll(cx).is_ready(),
            Self::Linked(observers) => observers
                .iter_mut()
                .any(|observer| Pin::new(observer).poll(cx).is_ready()),
        }
    }
}

struct CancelWake(Weak<CancellableWaiter>);

impl Wake for CancelWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if let Some(entry) = self.0.upgrade() {
            entry.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CancellationSource;

    #[test]
    fn release_cancel_and_drop_detach_signal_observers() {
        let source = CancellationSource::new();
        let token = source.token();
        let signal = &token.signals()[0];
        let gate = Semaphore::new(0, 1).unwrap();
        let first = gate.wait_async_cancellable(&token);
        let second = gate.wait_async_cancellable(&token);
        assert_eq!(signal.observer_count(), 2);
        gate.release(1).unwrap();
        assert!(first.is_completed_successfully());
        assert_eq!(signal.observer_count(), 1);
        source.cancel();
        assert!(second.is_cancelled());
        assert_eq!(signal.observer_count(), 0);

        let other = CancellationSource::new();
        let token = other.token();
        let signal = &token.signals()[0];
        let gate = Semaphore::new(0, 1).unwrap();
        let _task = gate.wait_async_cancellable(&token);
        assert_eq!(signal.observer_count(), 1);
        drop(gate);
        assert_eq!(signal.observer_count(), 0);
    }
}
