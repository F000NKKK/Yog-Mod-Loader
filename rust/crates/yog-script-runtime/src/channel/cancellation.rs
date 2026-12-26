//! A cancelled pending operation is removed under the channel's admission
//! gate. An admission that has already selected it wins; no task race can
//! consume a value on behalf of an independently cancelled observer.
use std::task::{Context, Wake, Waker};
use yog_sync::{Arc, Mutex, Weak};

use super::state::ChannelState;
use crate::{CancellationToken, cancellation::observers::CancellationObservers};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Read,
    Ready,
    Write,
}

pub(super) struct Registration<T> {
    state: Weak<ChannelState<T>>,
    pub(super) kind: Kind,
    observers: Mutex<Option<CancellationObservers>>,
}

impl<T> Registration<T> {
    pub(super) fn new(
        state: &Arc<ChannelState<T>>,
        kind: Kind,
        token: &CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Arc::downgrade(state),
            kind,
            observers: Mutex::new(Some(CancellationObservers::new(token.signals()))),
        })
    }

    pub(super) fn detach(&self) {
        let observers = self.observers.lock().take();
        drop(observers);
    }
}

impl<T: Send + Sync + 'static> Registration<T> {
    pub(super) fn register(self: &Arc<Self>) {
        let waker = Waker::from(Arc::new(CancelWake(Arc::downgrade(self))));
        let mut cx = Context::from_waker(&waker);
        let ready = self
            .observers
            .lock()
            .as_mut()
            .is_some_and(|observers| observers.ready(&mut cx));
        if ready {
            self.cancel();
        }
    }

    fn cancel(self: &Arc<Self>) {
        if let Some(state) = self.state.upgrade() {
            state.cancel_pending(self);
        }
    }
}

struct CancelWake<T>(Weak<Registration<T>>);

impl<T: Send + Sync + 'static> Wake for CancelWake<T> {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        if let Some(registration) = self.0.upgrade() {
            registration.cancel();
        }
    }
}
