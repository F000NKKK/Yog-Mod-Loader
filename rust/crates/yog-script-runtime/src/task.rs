//! Repeatable task observations, without cloning a user-owned result.

use std::{
    future::{Future, IntoFuture},
    pin::Pin,
    task::{Context, Poll},
};

use crate::{TaskError, TaskStatus, shared::Shared};
use yog_sync::Arc;

/// Results are shared handles, not deep copies of the user's objects.
pub type TaskOutcome<T> = Result<Arc<T>, TaskError>;

enum Storage<T> {
    Ready(TaskOutcome<T>),
    Pending(Arc<Shared<T>>),
    // Only services with a contextual wait prohibition allocate this
    // wrapper; ordinary eager tasks never allocate or call a guard.
    Guarded(Arc<Guarded<T>>),
}

type WaitGuard = dyn Fn() -> Option<TaskError> + Send + Sync;

struct Guarded<T> {
    shared: Arc<Shared<T>>,
    refusal: Arc<WaitGuard>,
}

impl<T> Guarded<T> {
    fn poll<R>(
        &self,
        registration: &mut Option<usize>,
        cx: &Context<'_>,
        project: impl Fn(&TaskOutcome<T>) -> R,
    ) -> Poll<R> {
        // Evaluate outside the state lock and at observation time, not
        // only at handle creation. A refused wait is local to the observer;
        // the actual producer and unrelated waiters remain untouched.
        if let Some(error) = (self.refusal)() {
            self.shared.unregister(registration);
            let outcome = self.shared.result().unwrap_or(Err(error));
            return Poll::Ready(project(&outcome));
        }
        self.shared.poll_outcome(registration, cx, project)
    }
}

impl<T> Storage<T> {
    fn shared(&self) -> Option<&Arc<Shared<T>>> {
        match self {
            Self::Ready(_) => None,
            Self::Pending(shared) => Some(shared),
            Self::Guarded(guarded) => Some(&guarded.shared),
        }
    }
}

impl<T> Clone for Storage<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Ready(value) => Self::Ready(value.clone()),
            Self::Pending(shared) => Self::Pending(Arc::clone(shared)),
            Self::Guarded(guarded) => Self::Guarded(Arc::clone(guarded)),
        }
    }
}

/// A clonable handle to an eager operation. Awaiting a handle observes its
/// outcome; it does not start, restart, or cancel the operation.
pub struct Task<T> {
    storage: Storage<T>,
}

impl<T> Clone for Task<T> {
    fn clone(&self) -> Self {
        Self {
            storage: self.storage.clone(),
        }
    }
}

impl<T> Task<T> {
    pub(crate) fn pending(shared: Arc<Shared<T>>) -> Self {
        Self {
            storage: Storage::Pending(shared),
        }
    }

    #[cfg(test)]
    pub(crate) fn observer_count(&self) -> usize {
        self.storage
            .shared()
            .map_or(0, |shared| shared.observer_count())
    }

    /// Identity of a pending completion, used only while retaining the task.
    pub(crate) fn pending_identity(&self) -> Option<usize> {
        self.storage
            .shared()
            .map(|shared| Arc::as_ptr(shared) as usize)
    }

    /// Identity of a contextual guard, while retaining its guarded handle.
    pub(crate) fn wait_guard_identity(&self) -> Option<usize> {
        match &self.storage {
            Storage::Guarded(guarded) => Some(Arc::as_ptr(guarded) as usize),
            _ => None,
        }
    }

    /// Attach an internal contextual refusal to pending wait observations.
    /// A refusal faults only that observer, not the shared task. Ready values
    /// keep their normal outcome. Used by service owners to prohibit waiting
    /// on the very worker currently awaiting them.
    #[doc(hidden)]
    #[must_use]
    pub fn with_wait_guard(
        self,
        refuse: impl Fn() -> Option<TaskError> + Send + Sync + 'static,
    ) -> Self {
        if matches!(&self.storage, Storage::Ready(_)) {
            return self;
        }
        self.with_wait_guard_arc(Arc::new(refuse))
    }

    fn with_wait_guard_arc(mut self, refusal: Arc<WaitGuard>) -> Self {
        self.storage = match self.storage {
            Storage::Ready(outcome) => Storage::Ready(outcome),
            Storage::Pending(shared) => Storage::Guarded(Arc::new(Guarded { shared, refusal })),
            Storage::Guarded(previous) => {
                let earlier = Arc::clone(&previous.refusal);
                Storage::Guarded(Arc::new(Guarded {
                    shared: Arc::clone(&previous.shared),
                    refusal: Arc::new(move || earlier().or_else(|| refusal())),
                }))
            }
        };
        self
    }

    /// Join coordinators observe the actual terminal state, not a local
    /// wait refusal: otherwise WhenAny could select a still-pending task.
    pub(crate) fn observe_terminal(&self) -> TaskFuture<T> {
        match &self.storage {
            Storage::Guarded(guarded) => TaskFuture {
                storage: Storage::Pending(Arc::clone(&guarded.shared)),
                registration: None,
            },
            _ => self.observe(),
        }
    }

    /// A one-input combination cannot settle before that input. Preserve
    /// its wait prohibition even when the combination was created elsewhere.
    pub(crate) fn forward_wait_guard<U>(&self, output: Task<U>) -> Task<U> {
        match &self.storage {
            Storage::Guarded(guarded) => output.with_wait_guard_arc(Arc::clone(&guarded.refusal)),
            _ => output,
        }
    }

    /// Eagerly execute a compiled async frame up to its first suspension.
    /// Pending work uses the scheduler entered by its host; a ready frame
    /// does not require a scheduler. Awaiting the returned task is repeatable.
    pub fn start<F>(future: F) -> Self
    where
        T: Send + Sync + 'static,
        F: Future<Output = Result<T, TaskError>> + Send + 'static,
    {
        crate::scheduler::start_current(future)
    }

    /// Schedule an authored synchronous job on the current Yog worker pool.
    /// Unlike an eager async prefix, the job is never evaluated by its caller.
    #[must_use]
    pub fn run<F>(work: F) -> Self
    where
        T: Send + Sync + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        crate::scheduler::run_current(work)
    }

    /// Execute a frame whose result is already a shared owner. This is the
    /// native representation of an authored Task<Shared<T>>: observers
    /// receive that same Arc, not an Arc around a second Arc.
    pub fn start_shared<F>(future: F) -> Self
    where
        T: Send + Sync + 'static,
        F: Future<Output = TaskOutcome<T>> + Send + 'static,
    {
        crate::scheduler::start_current_shared(future)
    }

    pub(crate) fn from_outcome(outcome: TaskOutcome<T>) -> Self {
        Self {
            storage: Storage::Ready(outcome),
        }
    }

    /// A task already successfully completed. No pending state or wait queue.
    #[must_use]
    pub fn from_result(value: T) -> Self {
        Self::from_outcome(Ok(Arc::new(value)))
    }

    /// A task already terminated with a failure or cancellation.
    #[must_use]
    pub fn from_error(error: TaskError) -> Self {
        Self {
            storage: Storage::Ready(Err(error)),
        }
    }

    /// Check completion without parking the current thread.
    #[must_use]
    pub fn status(&self) -> TaskStatus {
        match &self.storage {
            Storage::Ready(result) => TaskStatus::outcome(result),
            Storage::Pending(shared) => shared.status(),
            Storage::Guarded(guarded) => guarded.shared.status(),
        }
    }

    #[must_use]
    pub fn is_completed(&self) -> bool {
        self.status() != TaskStatus::Pending
    }

    #[must_use]
    pub fn is_completed_successfully(&self) -> bool {
        self.status() == TaskStatus::Succeeded
    }

    #[must_use]
    pub fn is_faulted(&self) -> bool {
        self.status() == TaskStatus::Faulted
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.status() == TaskStatus::Cancelled
    }

    /// The current completed outcome, if any. This never blocks.
    #[must_use]
    pub fn result(&self) -> Option<TaskOutcome<T>> {
        match &self.storage {
            Storage::Ready(result) => Some(result.clone()),
            Storage::Pending(shared) => shared.result(),
            Storage::Guarded(guarded) => guarded.shared.result(),
        }
    }

    /// Every call creates an independently cancellable observer of this task.
    #[must_use]
    pub fn observe(&self) -> TaskFuture<T> {
        self.clone().into_future()
    }

    /// Observe completion without retaining or cloning a discarded result.
    /// The authored await still propagates faults and cancellation.
    #[doc(hidden)]
    #[must_use]
    pub fn observe_completion(&self) -> TaskCompletionFuture<'_, T> {
        TaskCompletionFuture {
            task: self,
            registration: None,
        }
    }

    fn poll_borrowed<R>(
        &self,
        registration: &mut Option<usize>,
        cx: &Context<'_>,
        project: impl Fn(&TaskOutcome<T>) -> R,
    ) -> Poll<R> {
        match &self.storage {
            Storage::Ready(outcome) => Poll::Ready(project(outcome)),
            Storage::Pending(shared) => shared.poll_outcome(registration, cx, project),
            Storage::Guarded(guarded) => guarded.poll(registration, cx, project),
        }
    }

    fn unregister_borrowed(&self, registration: &mut Option<usize>) {
        if let Some(shared) = self.storage.shared() {
            shared.unregister(registration);
        }
    }
}

impl<T: Copy> Task<T> {
    /// Observe an authored scalar value without retaining another task/result
    /// handle. The compiler borrows the task for the duration of this await.
    #[doc(hidden)]
    #[must_use]
    pub fn observe_value(&self) -> TaskValueFuture<'_, T> {
        TaskValueFuture {
            task: self,
            registration: None,
        }
    }
}

/// A borrowed, repeatable copy-valued observation. It uses the same waiter
/// registry as the owning observation; dropping it only unregisters its waker.
#[doc(hidden)]
pub struct TaskValueFuture<'a, T> {
    task: &'a Task<T>,
    registration: Option<usize>,
}

fn copy_outcome<T: Copy>(outcome: &TaskOutcome<T>) -> Result<T, TaskError> {
    outcome.as_ref().map(|value| **value).map_err(Clone::clone)
}

impl<T: Copy> Future for TaskValueFuture<'_, T> {
    type Output = Result<T, TaskError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let observer = self.get_mut();
        observer
            .task
            .poll_borrowed(&mut observer.registration, cx, copy_outcome)
    }
}

impl<T> Drop for TaskValueFuture<'_, T> {
    fn drop(&mut self) {
        self.task.unregister_borrowed(&mut self.registration);
    }
}

/// A completion-only observer of an already retained task. No result owner
/// is manufactured, even when the payload is not Copy.
#[doc(hidden)]
pub struct TaskCompletionFuture<'a, T> {
    task: &'a Task<T>,
    registration: Option<usize>,
}

fn completion_outcome<T>(outcome: &TaskOutcome<T>) -> Result<(), TaskError> {
    outcome.as_ref().map(|_| ()).map_err(Clone::clone)
}

impl<T> Future for TaskCompletionFuture<'_, T> {
    type Output = Result<(), TaskError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let observer = self.get_mut();
        observer
            .task
            .poll_borrowed(&mut observer.registration, cx, completion_outcome)
    }
}

impl<T> Drop for TaskCompletionFuture<'_, T> {
    fn drop(&mut self) {
        self.task.unregister_borrowed(&mut self.registration);
    }
}

impl<T> IntoFuture for Task<T> {
    type Output = TaskOutcome<T>;
    type IntoFuture = TaskFuture<T>;

    fn into_future(self) -> Self::IntoFuture {
        TaskFuture {
            storage: self.storage,
            registration: None,
        }
    }
}

/// Waiting does not own the producer. Dropping this future merely removes its
/// waker registration, leaving the task and other observers unaffected.
pub struct TaskFuture<T> {
    storage: Storage<T>,
    registration: Option<usize>,
}

impl<T> Future for TaskFuture<T> {
    type Output = TaskOutcome<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let observer = self.get_mut();
        match &observer.storage {
            Storage::Ready(outcome) => Poll::Ready(outcome.clone()),
            Storage::Pending(shared) => shared.poll(&mut observer.registration, cx),
            Storage::Guarded(guarded) => guarded.poll(&mut observer.registration, cx, Clone::clone),
        }
    }
}

impl<T> Drop for TaskFuture<T> {
    fn drop(&mut self) {
        if let Some(shared) = self.storage.shared() {
            shared.unregister(&mut self.registration);
        }
    }
}

impl Task<()> {
    /// Schedule an independently observable cooperative yield now.
    /// This does not require the timer driver.
    #[must_use]
    pub fn start_yield() -> Self {
        Self::start(Self::await_yield())
    }

    /// The compiler can fuse an immediately awaited yield into its enclosing
    /// frame. The first poll suspends; no timer or child Task is allocated.
    ///
    /// # Errors
    /// The caller is outside an entered Yog scheduler.
    #[doc(hidden)]
    pub async fn await_yield() -> Result<(), TaskError> {
        if tokio::runtime::Handle::try_current().is_err() {
            return Err(TaskError::fault("yield requires an entered Yog scheduler"));
        }
        tokio::task::yield_now().await;
        Ok(())
    }

    /// Publish cancellation from an internal signal or timer authority.
    /// This is deliberately unavailable to ordinary task observers.
    pub(crate) fn cancel_signal(&self) {
        if let Some(shared) = self.storage.shared() {
            shared.complete(Err(TaskError::Cancelled));
        }
    }

    /// Schedule an independently observable delay now on the entered
    /// timer scheduler. Dropping the returned handle does not stop it.
    #[must_use]
    pub fn start_delay(duration: std::time::Duration) -> Self {
        crate::scheduler::start_timer(duration, &crate::CancellationToken::none())
    }

    /// The materialized cancellation-aware delay. An already-cancelled
    /// token settles the handle without creating or scheduling a timer.
    /// A later token cancellation settles the handle before returning to
    /// its source, even if the timer frame has not yet been polled.
    #[must_use]
    pub fn start_cancellable_delay(
        duration: std::time::Duration,
        token: &crate::CancellationToken,
    ) -> Self {
        crate::scheduler::start_timer(duration, token)
    }

    #[must_use]
    pub fn start_seconds(seconds: f64) -> Self {
        Self::start_delay(crate::time_span::seconds_delay(seconds))
    }

    #[must_use]
    pub fn start_time_span(span: crate::TimeSpan) -> Self {
        Self::start_delay(span.delay())
    }

    /// Validate before returning a task, as the JVM Task.Delay overload
    /// faults its caller on an invalid duration, even when never awaited.
    ///
    /// # Errors
    /// Invalid or unrepresentable cancellable duration.
    pub fn start_cancellable_seconds(
        seconds: f64,
        token: &crate::CancellationToken,
    ) -> Result<Self, TaskError> {
        Ok(Self::start_cancellable_delay(
            crate::time_span::cancellable_seconds_delay(seconds)?,
            token,
        ))
    }

    /// The exact 100 ns tick validation precedes task construction.
    ///
    /// # Errors
    /// Negative duration or nanosecond overflow.
    pub fn start_cancellable_time_span(
        span: crate::TimeSpan,
        token: &crate::CancellationToken,
    ) -> Result<Self, TaskError> {
        Ok(Self::start_cancellable_delay(
            span.cancellable_delay()?,
            token,
        ))
    }

    /// Fused immediately-awaited host timer. The enclosing compiled frame
    /// owns its registration; no extra worker task or completion allocation.
    /// Requires a scheduler with a timer driver.
    ///
    /// # Errors
    /// The caller is outside a running scheduler.
    ///
    /// # Panics
    /// The entered scheduler has no timer driver. Generated Task::start
    /// captures this as a fault of the enclosing task.
    #[doc(hidden)]
    pub async fn await_delay(duration: std::time::Duration) -> Result<(), TaskError> {
        if tokio::runtime::Handle::try_current().is_err() {
            return Err(TaskError::fault("delay requires an entered Yog scheduler"));
        }
        tokio::time::sleep(duration).await;
        Ok(())
    }

    /// Dynamic Seconds delay in the enclosing frame.
    ///
    /// # Errors
    /// No entered timer scheduler.
    #[doc(hidden)]
    pub async fn await_seconds(seconds: f64) -> Result<(), TaskError> {
        Self::await_delay(crate::time_span::seconds_delay(seconds)).await
    }

    /// Validate dynamic Seconds before racing the timer and cancellation.
    ///
    /// # Errors
    /// Invalid duration, cancellation or unavailable scheduler.
    #[doc(hidden)]
    pub async fn await_cancellable_seconds(
        seconds: f64,
        token: &crate::CancellationToken,
    ) -> Result<(), TaskError> {
        let duration = crate::time_span::cancellable_seconds_delay(seconds)?;
        Self::await_cancellable_delay(duration, token).await
    }

    /// Dynamic TimeSpan delay in the enclosing frame.
    ///
    /// # Errors
    /// No entered timer scheduler.
    #[doc(hidden)]
    pub async fn await_time_span(span: crate::TimeSpan) -> Result<(), TaskError> {
        Self::await_delay(span.delay()).await
    }

    /// Validate exact TimeSpan ticks before racing cancellation.
    ///
    /// # Errors
    /// Invalid duration, overflow, cancellation or unavailable scheduler.
    #[doc(hidden)]
    pub async fn await_cancellable_time_span(
        span: crate::TimeSpan,
        token: &crate::CancellationToken,
    ) -> Result<(), TaskError> {
        Self::await_cancellable_delay(span.cancellable_delay()?, token).await
    }

    /// The same fused timer, with the token's cancellation-first selection.
    /// Dropping the losing timer or token observer releases its registration.
    ///
    /// # Errors
    /// Cancellation or an unavailable scheduler.
    /// # Panics
    /// An entered scheduler without a timer driver, as in `await_delay`.
    #[doc(hidden)]
    pub async fn await_cancellable_delay(
        duration: std::time::Duration,
        token: &crate::CancellationToken,
    ) -> Result<(), TaskError> {
        token.race(Self::await_delay(duration)).await
    }
}
