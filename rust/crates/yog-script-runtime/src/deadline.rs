//! A reschedulable cancellation deadline on the existing timer driver.
//! The lease linearizes replacement against firing, without holding any
//! source lock while publishing cancellation or calling a waker.

use tokio::{task::AbortHandle, time::Sleep};
use yog_sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::{CancellationToken, Scheduler, Task};

pub(crate) struct Deadline {
    claimed: Arc<AtomicBool>,
    abort: AbortHandle,
}

impl Deadline {
    pub(crate) fn new(
        scheduler: &Scheduler,
        sleep: Sleep,
        token: CancellationToken,
        signal: Task<()>,
    ) -> Self {
        let claimed = Arc::new(AtomicBool::new(false));
        let claim = Arc::clone(&claimed);
        let abort = scheduler.spawn_deadline(async move {
            tokio::select! {
                biased;
                _ = token.cancelled() => { claim.store(true, Ordering::Release); }
                _ = sleep => {
                    if !claim.swap(true, Ordering::AcqRel) {
                        signal.cancel_signal();
                    }
                }
            }
        });
        Self { claimed, abort }
    }

    /// True if replacement or disarming wins the race against the timer.
    /// A claimed timer must be allowed to publish its terminal signal.
    pub(crate) fn revoke(&self) -> bool {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return false;
        }
        self.abort.abort();
        true
    }
}

impl Drop for Deadline {
    fn drop(&mut self) {
        self.revoke();
    }
}
