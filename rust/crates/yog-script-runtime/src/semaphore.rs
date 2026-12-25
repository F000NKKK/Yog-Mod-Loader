//! Eager FIFO semaphore admission. Queued work has the same repeatable
//! Task completion as the rest of the runtime; no executor is needed.
use std::collections::VecDeque;

use yog_sync::{Arc, Mutex};

use crate::{ScriptCompletionSource, Task, TaskError};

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
    waiting: VecDeque<ScriptCompletionSource<()>>,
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
        state.waiting.push_back(source);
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
    first: Option<ScriptCompletionSource<()>>,
    rest: Vec<ScriptCompletionSource<()>>,
}

impl WakeBatch {
    fn complete(self) {
        for waiter in self.first.into_iter().chain(self.rest) {
            waiter.try_set_result(());
        }
    }
}
