//! The unique completion authority for a pending task.

use crate::{Task, TaskError, TaskOutcome, shared::Shared};
use yog_sync::Arc;

/// Settles a task from a state machine, I/O driver or external event.
/// This authority is not clonable; callers may share it explicitly via Arc.
pub struct TaskCompletionSource<T> {
    shared: Option<Arc<Shared<T>>>,
}

impl<T> Default for TaskCompletionSource<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> TaskCompletionSource<T> {
    /// Creates an incomplete task and its sole completion source.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shared: Some(Arc::new(Shared::pending())),
        }
    }

    /// Each observer shares the same eventual outcome.
    #[must_use]
    pub fn task(&self) -> Task<T> {
        let Some(shared) = &self.shared else {
            unreachable!("only a consuming finish removes completion authority")
        };
        Task::pending(Arc::clone(shared))
    }

    /// Returns false if another terminal outcome already won.
    pub fn try_set_result(&self, value: T) -> bool {
        self.shared
            .as_ref()
            .is_some_and(|shared| shared.complete_value(value))
    }

    /// Returns false if another terminal outcome already won.
    pub fn try_set_error(&self, error: TaskError) -> bool {
        self.complete(Err(error))
    }

    pub fn try_cancel(&self) -> bool {
        self.try_set_error(TaskError::Cancelled)
    }

    /// The sole scheduled producer can settle and relinquish its authority
    /// at once, avoiding a redundant abandonment check on drop.
    pub(crate) fn finish(mut self, outcome: TaskOutcome<T>) {
        if let Some(shared) = self.shared.take() {
            shared.complete(outcome);
        }
    }

    /// A disposed authored cancellation source can no longer signal, but
    /// its existing tokens must remain non-cancelled (and pending forever).
    /// Ordinary tasks must still report abandoned completion authorities.
    pub(crate) fn leave_pending(&mut self) {
        self.shared.take();
    }

    pub(crate) fn complete(&self, outcome: TaskOutcome<T>) -> bool {
        self.shared
            .as_ref()
            .is_some_and(|shared| shared.complete(outcome))
    }
}

impl<T> Drop for TaskCompletionSource<T> {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.take() {
            shared.complete(Err(TaskError::Abandoned));
        }
    }
}

/// Authored TaskCompletionSource ownership. Unlike a host producer lease, an
/// unreachable script source does not fault a task that was already published.
/// It preserves the same completion object and observer behavior.
pub struct ScriptCompletionSource<T> {
    source: TaskCompletionSource<T>,
}

impl<T> Default for ScriptCompletionSource<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> ScriptCompletionSource<T> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            source: TaskCompletionSource::new(),
        }
    }

    #[must_use]
    pub fn task(&self) -> Task<T> {
        self.source.task()
    }

    pub fn try_set_result(&self, value: T) -> bool {
        self.source.try_set_result(value)
    }

    /// # Errors
    /// The task has already been settled.
    pub fn set_result(&self, value: T) -> Result<(), TaskError> {
        self.try_set_result(value)
            .then_some(())
            .ok_or_else(settled_already)
    }

    /// An authored Error is lowered to its immutable message. A rejected
    /// transition does not allocate the shared failure payload.
    pub fn try_set_exception(&self, message: &str) -> bool {
        self.source
            .shared
            .as_ref()
            .is_some_and(|shared| shared.complete_fault(message))
    }

    /// # Errors
    /// The task has already been settled.
    pub fn set_exception(&self, message: &str) -> Result<(), TaskError> {
        self.try_set_exception(message)
            .then_some(())
            .ok_or_else(settled_already)
    }

    pub fn try_cancel(&self) -> bool {
        self.source.try_cancel()
    }

    /// # Errors
    /// The task has already been settled.
    pub fn cancel(&self) -> Result<(), TaskError> {
        self.try_cancel().then_some(()).ok_or_else(settled_already)
    }
}

impl<T> Drop for ScriptCompletionSource<T> {
    fn drop(&mut self) {
        self.source.leave_pending();
    }
}

fn settled_already() -> TaskError {
    TaskError::fault("the task is settled already")
}
