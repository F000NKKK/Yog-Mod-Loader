//! Native worker scheduling for compiled stackless state machines. Rust
//! futures carry their generated frame and resume points; the executor only
//! determines which ready frame runs, and parks when there is no ready work.

use std::{
    future::{Future, poll_fn},
    io,
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::{Pin, pin},
    task::{Context, Poll, Waker},
    time::Duration,
};

use crate::{CancellationToken, DriverPlan, SchedulerPlan, Task, TaskCompletionSource, TaskError};
use tokio::{
    runtime::{Builder, Handle, Runtime, RuntimeFlavor},
    task::AbortHandle,
};
use yog_sync::Arc;

/// A multi-worker, work-stealing scheduler. Own it at the application or
/// mod-host boundary, rather than starting an executor for each task.
pub struct Scheduler {
    runtime: Option<Runtime>,
    drivers: DriverPlan,
    workers: NonZeroUsize,
    join_failed: bool,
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
            drivers: plan.drivers,
            workers: plan.workers,
            join_failed: false,
        })
    }

    /// Prepare a timer on this scheduler, without scheduling a task yet.
    pub(crate) fn deadline_timer(
        &self,
        duration: Duration,
    ) -> Result<crate::deadline::PreparedDeadline, TaskError> {
        if !matches!(self.drivers, DriverPlan::Timers | DriverPlan::Full) {
            return Err(TaskError::fault(
                "cancellation deadline requires a timer driver",
            ));
        }
        self.with_context(|| crate::deadline::PreparedDeadline::current(duration))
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
        let runtime = self.runtime.as_ref().expect("active scheduler");
        spawn_on(runtime.handle(), future)
    }

    /// Compute independent owned jobs in at most the configured number of
    /// worker groups and return their results in submission order. A small
    /// unit or a one-worker plan uses the direct route. There is no separate
    /// executor, and no partial result is published after a failure.
    ///
    /// # Errors
    /// The operation faults, panics or a scheduled group is cancelled.
    /// Dropping the barrier aborts pending groups; CPU-bound work already
    /// running is not preempted.
    pub async fn map_owned<T, R, F>(&self, input: Vec<T>, operation: F) -> Result<Vec<R>, TaskError>
    where
        T: Send + 'static,
        R: Send + 'static,
        F: Fn(T) -> Result<R, TaskError> + Send + Sync + 'static,
    {
        let runtime = self.runtime.as_ref().expect("active scheduler");
        crate::parallel_batch::map_owned(runtime.handle(), self.workers, input, operation).await
    }

    /// Enter this scheduler only for synchronous creation of compiled tasks.
    /// No new pool is created per call, and nested entries restore the caller.
    pub fn with_context<R>(&self, action: impl FnOnce() -> R) -> R {
        let runtime = self.runtime.as_ref().expect("active scheduler");
        let _entered = runtime.enter();
        action()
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
        self.spawn_fallible(async move { token.race(async move { Ok(future.await) }).await })
    }

    /// Drive a lifecycle future on this scheduler from the synchronous
    /// host boundary. A call inside another executor is rejected rather
    /// than nesting a blocking runtime and panicking.
    ///
    /// # Errors
    /// The scheduler is stopped, a runtime is entered, or the future panics.
    pub fn block_on<F: Future>(&self, future: F) -> Result<F::Output, TaskError> {
        if Handle::try_current().is_ok() {
            return Err(TaskError::fault(
                "cannot block a scheduler worker on host lifecycle",
            ));
        }
        let runtime = self
            .runtime
            .as_ref()
            .ok_or_else(|| TaskError::fault("scheduler has stopped"))?;
        catch_unwind(AssertUnwindSafe(|| runtime.block_on(future))).map_err(TaskError::from_panic)
    }

    /// Cancel pending tasks and join every worker, including blocking jobs.
    /// Unlike timeout/background shutdown, a successful return certifies
    /// that this scheduler cannot execute more native code. This is for
    /// library retirement; uncooperative work must be stopped by its owner.
    /// Independent threads and other executors are not covered by this join.
    ///
    /// # Errors
    /// Called within an executor, or worker shutdown panicked.
    /// A worker calling this boundary is rejected without taking the runtime.
    pub fn shutdown_join(&mut self) -> Result<(), TaskError> {
        if Handle::try_current().is_ok() {
            return Err(TaskError::fault(
                "cannot join a scheduler from an executor worker",
            ));
        }
        if self.join_failed {
            return Err(TaskError::fault("previous scheduler join failed"));
        }
        if let Some(runtime) = self.runtime.take()
            && let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(runtime)))
        {
            self.join_failed = true;
            return Err(TaskError::from_panic(panic));
        }
        Ok(())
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

/// Poll an eagerly invoked generated frame once on its caller, then transfer
/// the same pinned state to the current scheduler only if it suspends.
pub(crate) fn start_current<T, F>(future: F) -> Task<T>
where
    T: Send + Sync + 'static,
    F: Future<Output = Result<T, TaskError>> + Send + 'static,
{
    start_current_with(future, Arc::new)
}

pub(crate) fn start_current_shared<T, F>(future: F) -> Task<T>
where
    T: Send + Sync + 'static,
    F: Future<Output = crate::TaskOutcome<T>> + Send + 'static,
{
    start_current_with(future, std::convert::identity)
}

fn start_current_with<T, U, F, Publish>(future: F, publish: Publish) -> Task<T>
where
    T: Send + Sync + 'static,
    U: Send + 'static,
    F: Future<Output = Result<U, TaskError>> + Send + 'static,
    Publish: FnOnce(U) -> Arc<T> + Send + 'static,
{
    let mut future = Box::pin(future);
    // The first worker poll always refreshes any registered waker. Completion
    // between this poll and scheduling is observed on that worker poll.
    let mut context = Context::from_waker(Waker::noop());
    match poll_frame(future.as_mut(), &mut context) {
        Poll::Ready(Ok(value)) => Task::from_outcome(Ok(publish(value))),
        Poll::Ready(Err(error)) => Task::from_error(error),
        Poll::Pending => match Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => {
                spawn_on_with(&handle, future, publish).task()
            }
            _ => Task::from_error(TaskError::fault(
                "pending task requires an entered Yog scheduler",
            )),
        },
    }
}

/// A pool job has no eager prefix. Submit its owned frame exactly once;
/// do not create an executor or run it on the calling thread.
pub(crate) fn run_current<T, F>(work: F) -> Task<T>
where
    T: Send + Sync + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let handle = match Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => handle,
        _ => {
            return Task::from_error(TaskError::fault(
                "Task.Run requires an entered Yog scheduler",
            ));
        }
    };
    spawn_on(&handle, async move { Ok(work()) }).task()
}

/// A materialized timer has no user prefix to poll eagerly. Construct
/// the monotonic deadline at the call, then schedule its one owned frame
/// directly. This avoids start_current's speculative Box and noop poll.
pub(crate) fn start_timer(duration: Duration, token: &CancellationToken) -> Task<()> {
    if token.is_cancelled() {
        return Task::from_error(TaskError::Cancelled);
    }
    let handle = match Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => handle,
        _ => return Task::from_error(TaskError::fault("delay requires an entered Yog scheduler")),
    };
    let timer = match catch_unwind(AssertUnwindSafe(|| tokio::time::sleep(duration))) {
        Ok(timer) => timer,
        Err(panic) => return Task::from_error(TaskError::from_panic(panic)),
    };
    // A None token does not allocate or register cancellation observation.
    if !token.can_be_cancelled() {
        return spawn_on(&handle, async move {
            timer.await;
            Ok(())
        })
        .task();
    }
    start_registered_timer(&handle, timer, token)
}

fn start_registered_timer(
    handle: &Handle,
    timer: tokio::time::Sleep,
    token: &CancellationToken,
) -> Task<()> {
    let completion = TaskCompletionSource::new();
    let task = completion.task();
    let registration = crate::delay_cancellation::DelayCancellation::attach(task.clone(), token);
    let guard = ScheduledCompletion {
        completion: Some(completion),
    };
    if task.is_completed() {
        return task;
    }
    let cancelled = task.observe();
    let future = async move {
        tokio::select! {
            biased;
            _ = cancelled => Err(TaskError::Cancelled),
            _ = timer => Ok(()),
        }
    };
    handle.spawn(async move {
        run(future, guard, Arc::new).await;
        // Expiry and shutdown release the weak token subscriptions too.
        drop(registration);
    });
    task
}

fn spawn_on<T, F>(handle: &Handle, future: F) -> ScheduledTask<T>
where
    T: Send + Sync + 'static,
    F: Future<Output = Result<T, TaskError>> + Send + 'static,
{
    spawn_on_with(handle, future, Arc::new)
}

fn spawn_on_with<T, U, F, Publish>(handle: &Handle, future: F, publish: Publish) -> ScheduledTask<T>
where
    T: Send + Sync + 'static,
    U: Send + 'static,
    F: Future<Output = Result<U, TaskError>> + Send + 'static,
    Publish: FnOnce(U) -> Arc<T> + Send + 'static,
{
    let completion = TaskCompletionSource::new();
    let task = completion.task();
    let guard = ScheduledCompletion {
        completion: Some(completion),
    };
    // A single worker task owns the frame and completion guard.
    let abort = handle.spawn(run(future, guard, publish)).abort_handle();
    ScheduledTask { task, abort }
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

async fn run<T, U, F, Publish>(future: F, guard: ScheduledCompletion<T>, publish: Publish)
where
    F: Future<Output = Result<U, TaskError>>,
    Publish: FnOnce(U) -> Arc<T>,
{
    let mut future = pin!(future);
    let outcome = poll_fn(|cx| poll_frame(future.as_mut(), cx)).await;
    guard.finish(outcome.map(publish));
}

fn poll_frame<T, F>(future: Pin<&mut F>, cx: &mut Context<'_>) -> Poll<Result<T, TaskError>>
where
    F: Future<Output = Result<T, TaskError>>,
{
    match catch_unwind(AssertUnwindSafe(|| future.poll(cx))) {
        Ok(result) => result,
        Err(panic) => Poll::Ready(Err(TaskError::from_panic(panic))),
    }
}
