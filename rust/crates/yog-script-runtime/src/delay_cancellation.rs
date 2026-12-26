//! Eager cancellation of a materialized delay, independent of timer polling.
//! The timer frame owns its subscription; cancellation signals retain it weakly.

use std::task::{Context, Wake, Waker};

use crate::{CancellationToken, Task, cancellation::observers::CancellationObservers};
use yog_sync::{Arc, Mutex, Weak};

pub(crate) struct DelayCancellation {
    task: Task<()>,
    observers: Mutex<Option<CancellationObservers>>,
}

impl DelayCancellation {
    pub(crate) fn attach(task: Task<()>, token: &CancellationToken) -> Arc<Self> {
        let registration = Arc::new(Self {
            task,
            observers: Mutex::new(Some(CancellationObservers::new(token.signals()))),
        });
        registration.register();
        registration
    }

    fn register(self: &Arc<Self>) {
        let waker = Waker::from(Arc::new(DelayWake(Arc::downgrade(self))));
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

    fn cancel(&self) {
        // Publish the terminal outcome before returning to the cancellation
        // source, without holding the subscription lock during callbacks.
        self.task.cancel_signal();
        let observers = self.observers.lock().take();
        drop(observers);
    }
}

struct DelayWake(Weak<DelayCancellation>);

impl Wake for DelayWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if let Some(registration) = self.0.upgrade() {
            registration.cancel();
        }
    }
}
