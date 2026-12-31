//! Eager reset events with the same task completion authority as Semaphore.

use std::{collections::VecDeque, mem};

use yog_sync::{Arc, Mutex};

use crate::{ScriptCompletionSource, Task, TaskError, publication::Publication};

/// A manual reset remains set until Reset; automatic reset admits one waiter
/// and stores at most one signal when there is no waiter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignalReset {
    Manual,
    Automatic,
}

/// Shared event identity. Cloning the handle never copies its flag or queue.
#[derive(Clone)]
pub struct Signal {
    inner: Arc<Inner>,
}

struct Inner {
    reset: SignalReset,
    ready: Task<()>,
    state: Mutex<State>,
}

struct State {
    set: bool,
    waiting: VecDeque<ScriptCompletionSource<()>>,
}

impl Signal {
    #[must_use]
    pub fn new(initial_state: bool, reset: SignalReset) -> Self {
        Self {
            inner: Arc::new(Inner {
                reset,
                ready: Task::from_result(()),
                state: Mutex::new(State {
                    set: initial_state,
                    waiting: VecDeque::new(),
                }),
            }),
        }
    }

    #[must_use]
    pub fn is_set(&self) -> bool {
        self.inner.state.lock().set
    }

    pub fn reset(&self) {
        self.inner.state.lock().set = false;
    }

    /// Commit the admission under the flag lock, then publish completions
    /// outside it. A reentrant observer cannot steal an admitted signal.
    pub fn set(&self) {
        if self.inner.reset == SignalReset::Automatic {
            let admitted = {
                let mut state = self.inner.state.lock();
                let admitted = state.waiting.pop_front();
                if admitted.is_none() {
                    state.set = true;
                }
                admitted
            };
            if let Some(waiter) = admitted {
                waiter.try_set_result(());
            }
            return;
        }
        let admitted = {
            let mut state = self.inner.state.lock();
            state.set = true;
            mem::take(&mut state.waiting)
        };
        let mut publication = Publication::default();
        for waiter in admitted {
            publication.run(|| {
                waiter.try_set_result(());
            });
        }
        publication.finish();
    }

    /// Observing or dropping the returned task does not repeat or revoke
    /// the already admitted wait. No worker or timer driver is necessary.
    pub fn wait_async(&self) -> Task<()> {
        self.reserve().unwrap_or_else(|| self.inner.ready.clone())
    }

    /// Compiler direct-await path: no intermediate ready task allocation.
    ///
    /// # Errors
    /// The observed queued wait faults.
    pub async fn await_set(&self) -> Result<(), TaskError> {
        if let Some(task) = self.reserve() {
            task.await?;
        }
        Ok(())
    }

    fn reserve(&self) -> Option<Task<()>> {
        let mut state = self.inner.state.lock();
        if state.set {
            if self.inner.reset == SignalReset::Automatic {
                state.set = false;
            }
            return None;
        }
        let source = ScriptCompletionSource::new();
        let task = source.task();
        state.waiting.push_back(source);
        Some(task)
    }
}
