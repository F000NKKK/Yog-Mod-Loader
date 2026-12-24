//! Native worker scheduling for compiled stackless state machines. Rust
//! futures carry their generated frame and resume points; the executor only
//! determines which ready frame runs, and parks when there is no ready work.

use std::{
    any::Any,
    future::{Future, poll_fn},
    io,
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    task::Poll,
    time::Duration,
};

use crate::{CancellationToken, DriverPlan, SchedulerPlan, Task, TaskCompletionSource, TaskError};
use tokio::{
    runtime::{Builder, Runtime},
    task::AbortHandle,
};
use yog_sync::Arc;

/// A multi-worker, work-stealing scheduler. Own it at the application or
/// mod-host boundary, rather than starting an executor for each task.
pub struct Scheduler {
    runtime: Option<Runtime>,
}

impl Scheduler {
    /// The compiler or host supplies a worker plan. No one-thread-per-task
    /// assumption is made by generated state machines.
    ///
    /// # Errors
    /// The runtime could not allocate its worker pool or event driver.
    pub fn new(workers: NonZeroUsize) -> io::Result<Self> {
        Self::from_plan(SchedulerPlan::new(workers, DriverPlan::Full))
    }

    /// Build the native runtime from a typed, potentially compile-time plan.
    /// No driver is enabled implicitly when a more restricted plan is chosen.
    ///
    /// # Errors
    /// The worker pool or a requested event driver could not be initialized.
    pub fn from_plan(plan: SchedulerPlan) -> io::Result<Self> {
        let mut builder = Builder::new_multi_thread();
        builder.worker_threads(plan.workers.get());
        match plan.drivers {
            DriverPlan::Compute => {}
            DriverPlan::Timers => {
                builder.enable_time();
            }
            DriverPlan::Io => {
                builder.enable_io();
            }
            DriverPlan::Full => {
                builder.enable_time().enable_io();
            }
        }
        let runtime = builder.build()?;
        Ok(Self {
            runtime: Some(runtime),
        })
    }

    /// Schedule a future immediately, then return an independently observable
    /// task. Work runs even when no observer is currently waiting.
    pub fn spawn<T, F>(&self, future: F) -> ScheduledTask<T>
    where
        T: Send + Sync + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        self.spawn_fallible(async move { Ok(future.await) })
    }

    /// Like spawn, with a typed recoverable failure outcome.
    pub fn spawn_fallible<T, F>(&self, future: F) -> ScheduledTask<T>
    where
        T: Send + Sync + 'static,
        F: Future<Output = Result<T, TaskError>> + Send + 'static,
    {
        let completion = TaskCompletionSource::new();
        let task = completion.task();
        let guard = ScheduledCompletion {
            completion: Some(completion),
        };
        // One executor task owns the frame and completion guard. No extra
        // supervisor task or OS thread is allocated for every continuation.
        let Some(runtime) = self.runtime.as_ref() else {
            unreachable!("only a consuming shutdown can remove the scheduler")
        };
        let abort = runtime.spawn(run(future, guard)).abort_handle();
        ScheduledTask { task, abort }
    }

    /// Schedule a state machine under a cooperative cancellation context.
    /// Cancellation wins if both it and the result are ready in the same poll.
    pub fn spawn_with_cancellation<T, F>(
        &self,
        token: CancellationToken,
        future: F,
    ) -> ScheduledTask<T>
    where
        T: Send + Sync + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        self.spawn_fallible(async move {
            tokio::select! {
                biased;
                _ = token.cancelled() => Err(TaskError::Cancelled),
                value = future => Ok(value),
            }
        })
    }

    /// Cancel pending work and wait for worker shutdown up to the supplied
    /// time. Call at the synchronous host boundary, not from a scheduled task.
    pub fn shutdown(mut self, timeout: Duration) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(timeout);
        }
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // Dropping from an async context must not block or panic.
            runtime.shutdown_background();
        }
    }
}

/// An explicit cancellation authority and repeatable observation handle.
pub struct ScheduledTask<T> {
    task: Task<T>,
    abort: AbortHandle,
}

impl<T> ScheduledTask<T> {
    #[must_use]
    pub fn task(&self) -> Task<T> {
        self.task.clone()
    }

    /// Requests cancellation at a suspension point; blocking or CPU-only work
    /// cannot be forcibly interrupted. The terminal state is observed on Task.
    pub fn cancel(&self) {
        self.abort.abort();
    }
}

struct ScheduledCompletion<T> {
    completion: Option<TaskCompletionSource<T>>,
}

impl<T> ScheduledCompletion<T> {
    fn finish(mut self, outcome: crate::TaskOutcome<T>) {
        if let Some(completion) = self.completion.take() {
            completion.finish(outcome);
        }
    }
}

impl<T> Drop for ScheduledCompletion<T> {
    fn drop(&mut self) {
        // Also runs when the executor cancels before the first poll.
        if let Some(completion) = self.completion.take() {
            completion.finish(Err(TaskError::Cancelled));
        }
    }
}

async fn run<T, F>(future: F, guard: ScheduledCompletion<T>)
where
    F: Future<Output = Result<T, TaskError>>,
{
    let mut future = pin!(future);
    let outcome = poll_fn(|cx| {
        // An unwinding failure is captured at the poll boundary, so all
        // observers see the same fault. The generated frame stays in place.
        match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
            Ok(Poll::Ready(result)) => Poll::Ready(result),
            Ok(Poll::Pending) => Poll::Pending,
            Err(panic) => Poll::Ready(Err(TaskError::Fault(panic_text(&*panic)))),
        }
    })
    .await;
    guard.finish(outcome.map(Arc::new));
}

fn panic_text(payload: &(dyn Any + Send)) -> Arc<str> {
    if let Some(message) = payload.downcast_ref::<String>() {
        Arc::from(message.as_str())
    } else if let Some(message) = payload.downcast_ref::<&str>() {
        Arc::from(*message)
    } else {
        Arc::from("non-string panic payload")
    }
}
