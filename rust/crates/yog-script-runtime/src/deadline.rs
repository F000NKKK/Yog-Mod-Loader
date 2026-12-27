//! A reschedulable cancellation deadline on the existing timer driver.
//! The lease linearizes replacement against firing, without holding any
//! source lock while publishing cancellation or calling a waker.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    time::{Duration, Instant},
};
use tokio::{
    runtime::{Handle, RuntimeFlavor},
    task::AbortHandle,
    time::Sleep,
};
use yog_sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::{CancellationToken, Task, TaskError};

/// A checked timer and its already entered scheduler. Construction does
/// not schedule a worker or supersede any existing deadline.
pub(crate) struct PreparedDeadline {
    handle: Handle,
    sleep: Sleep,
}

impl PreparedDeadline {
    pub(crate) fn current(duration: Duration) -> Result<Self, TaskError> {
        let handle = Handle::try_current()
            .ok()
            .filter(|handle| handle.runtime_flavor() == RuntimeFlavor::MultiThread)
            .ok_or_else(|| {
                TaskError::fault("cancellation deadline requires an entered Yog scheduler")
            })?;
        let due = Instant::now()
            .checked_add(duration)
            .ok_or_else(|| TaskError::fault("cancellation deadline exceeds timer range"))?;
        let sleep = catch_unwind(AssertUnwindSafe(|| {
            tokio::time::sleep_until(tokio::time::Instant::from_std(due))
        }))
        .map_err(|payload| {
            crate::publication::discard_panic_payload(payload);
            TaskError::fault("cancellation deadline requires a timer driver")
        })?;
        Ok(Self { handle, sleep })
    }
}

pub(crate) struct Deadline {
    claimed: Arc<AtomicBool>,
    abort: AbortHandle,
}

impl Deadline {
    pub(crate) fn new(timer: PreparedDeadline, token: CancellationToken, signal: Task<()>) -> Self {
        let claimed = Arc::new(AtomicBool::new(false));
        let claim = Arc::clone(&claimed);
        let abort = timer
            .handle
            .spawn(async move {
                tokio::select! {
                    biased;
                    _ = token.cancelled() => { claim.store(true, Ordering::Release); }
                    _ = timer.sleep => {
                        if !claim.swap(true, Ordering::AcqRel) {
                            signal.cancel_signal();
                        }
                    }
                }
            })
            .abort_handle();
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
