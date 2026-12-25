//! Eager task combinations observe the existing completion states directly.
//! No scheduler job, child task, or polling loop is needed.

mod all;
mod any;
mod coordinator;
mod unit;

use crate::Task;
use yog_sync::Arc;

impl<T: Send + Sync + 'static> Task<T> {
    /// Complete with the shared results in input order, or the first observed
    /// failure/cancellation. Input operations are not cancelled on failure.
    #[must_use]
    pub fn when_all(tasks: &[Self]) -> Task<Vec<Arc<T>>> {
        if tasks.is_empty() {
            return Task::from_result(Vec::new());
        }
        coordinator::Coordinator::start(tasks, all::All::new(tasks.len()))
    }

    /// Return the original first completed task, even if it failed or was
    /// cancelled. If several are already terminal, input order wins.
    /// Empty input remains pending, as on the JVM.
    #[must_use]
    pub fn when_any(tasks: &[Self]) -> Task<Self> {
        coordinator::Coordinator::start(tasks, any::Any)
    }
}

impl Task<()> {
    /// The non-generic WhenAll overload does not collect unit results.
    #[must_use]
    pub fn when_all_void(tasks: &[Self]) -> Self {
        if tasks.is_empty() {
            return Self::from_result(());
        }
        coordinator::Coordinator::start(tasks, unit::AllUnit::new(tasks.len()))
    }
}

#[cfg(test)]
mod tests;
