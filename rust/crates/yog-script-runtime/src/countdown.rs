//! One-shot countdown with a shared, eagerly completed task.
use yog_sync::{Arc, Mutex};

use crate::{ScriptCompletionSource, Task, TaskError};

/// A countdown's aliases share both its count and completion.
#[derive(Clone)]
pub struct Countdown {
    inner: Arc<Inner>,
}

struct Inner {
    count: Mutex<i32>,
    done: ScriptCompletionSource<()>,
}

impl Countdown {
    /// # Errors
    /// The initial count cannot be negative.
    pub fn new(initial: i32) -> Result<Self, TaskError> {
        if initial < 0 {
            return Err(TaskError::fault("negative countdown count"));
        }
        let done = ScriptCompletionSource::new();
        if initial == 0 {
            done.try_set_result(());
        }
        Ok(Self {
            inner: Arc::new(Inner {
                count: Mutex::new(initial),
                done,
            }),
        })
    }

    /// # Errors
    /// The signal count must be positive and no greater than the current count.
    pub fn signal(&self, amount: i32) -> Result<bool, TaskError> {
        let completed = {
            let mut count = self.inner.count.lock();
            if amount <= 0 || amount > *count {
                return Err(TaskError::fault("invalid countdown signal count"));
            }
            *count -= amount;
            *count == 0
        };
        // Completion may wake observers that reenter this countdown.
        if completed {
            self.inner.done.try_set_result(());
        }
        Ok(completed)
    }

    /// # Errors
    /// The amount must be positive; a completed countdown cannot be reopened,
    /// and the new count must fit in i32.
    pub fn add_count(&self, amount: i32) -> Result<(), TaskError> {
        let mut count = self.inner.count.lock();
        if amount <= 0 || *count == 0 {
            return Err(TaskError::fault("invalid countdown increment"));
        }
        *count = count
            .checked_add(amount)
            .ok_or_else(|| TaskError::fault("countdown count overflow"))?;
        Ok(())
    }

    #[must_use]
    pub fn current_count(&self) -> i32 {
        *self.inner.count.lock()
    }

    #[must_use]
    pub fn is_set(&self) -> bool {
        self.inner.done.task().is_completed()
    }

    /// All waits observe the same completion, with no waiter-specific producer.
    pub fn wait_async(&self) -> Task<()> {
        self.inner.done.task()
    }

    /// # Errors
    /// The shared task faults.
    pub async fn await_set(&self) -> Result<(), TaskError> {
        self.wait_async().observe_completion().await
    }
}
