//! Linked authored cancellation owns detachable subscriptions, not a worker
//! or a permanent union of parent signals. Parent completion uses the same
//! terminal waker publication as ordinary Task observers.

use std::{
    collections::HashSet,
    future::Future,
    pin::Pin,
    task::{Context, Wake, Waker},
};

use crate::{CancellationSource, Task, TaskFuture};
use yog_sync::{Arc, Mutex, Weak};

pub(crate) struct ParentLinks {
    authority: Arc<CancellationSource>,
    observers: Mutex<Option<Vec<TaskFuture<()>>>>,
}

impl ParentLinks {
    pub(crate) fn attach<'a>(
        authority: Arc<CancellationSource>,
        signal: Task<()>,
        parents: impl Iterator<Item = &'a Task<()>>,
    ) -> Arc<Self> {
        let mut seen = HashSet::new();
        let mut observers: Vec<_> = parents
            .filter(|parent| seen.insert(parent.pending_identity()))
            .map(Task::observe)
            .collect();
        // A manual cancellation or the existing deadline also releases the
        // parent subscriptions immediately.
        observers.push(signal.observe());
        let links = Arc::new(Self {
            authority,
            observers: Mutex::new(Some(observers)),
        });
        links.register();
        links
    }

    fn register(self: &Arc<Self>) {
        let waker = Waker::from(Arc::new(LinkWake(Arc::downgrade(self))));
        let mut cx = Context::from_waker(&waker);
        let ready = {
            let mut slot = self.observers.lock();
            slot.as_mut().is_some_and(|observers| {
                observers
                    .iter_mut()
                    .any(|observer| Pin::new(observer).poll(&mut cx).is_ready())
            })
        };
        if ready {
            self.complete();
        }
    }

    fn complete(&self) {
        // Drain once. The existing source admission gate linearizes a
        // parent's cancellation against explicit disposal/manual cancel.
        let selected = self.observers.lock().take();
        if selected.is_some() {
            drop(selected);
            if !self.authority.is_cancelled() {
                let _ = self.authority.cancel_checked();
            }
        }
    }

    pub(crate) fn detach(&self) {
        let observers = self.observers.lock().take();
        drop(observers);
    }
}

/// Parent shared states never strongly retain their child source.
struct LinkWake(Weak<ParentLinks>);

impl Wake for LinkWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if let Some(links) = self.0.upgrade() {
            links.complete();
        }
    }
}
