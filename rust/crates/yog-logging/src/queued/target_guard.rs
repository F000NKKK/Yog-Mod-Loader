//! An in-flight target cannot wait for the drain that is awaiting it.
use std::future::Future;

use yog_script_runtime::TaskError;

use super::accounting::Accounting;

tokio::task_local! {
    static ACTIVE_TARGET: usize;
}

/// A queue's accounting allocation is its stable identity. Both logger and
/// worker own it; a flush observer also retains it to prevent address reuse.
pub(super) struct TargetGuard<'a> {
    owner: &'a Accounting,
}

impl<'a> TargetGuard<'a> {
    pub(super) fn new(owner: &'a Accounting) -> Self {
        Self { owner }
    }

    fn identity(&self) -> usize {
        std::ptr::from_ref(self.owner).addr()
    }

    pub(super) fn active(&self) -> bool {
        ACTIVE_TARGET
            .try_with(|active| *active == self.identity())
            .unwrap_or(false)
    }

    pub(super) fn fault() -> TaskError {
        TaskError::fault("a target cannot wait on its own queued logger")
    }

    /// Scope both synchronous future construction and actual polling. The
    /// factory is consumed before returning so an event need only be Send,
    /// not Sync, when its target returns a Send future without borrowing it.
    /// No scope surrounds the subsequent flush observer's wake.
    /// Independently scheduled tasks do not inherit Tokio task-local state.
    pub(super) fn invoke<F: Future, Make: FnOnce() -> F>(
        &self,
        make: Make,
    ) -> impl Future<Output = F::Output> + use<F, Make> {
        let identity = self.identity();
        let future = ACTIVE_TARGET.sync_scope(identity, make);
        ACTIVE_TARGET.scope(identity, future)
    }
}
