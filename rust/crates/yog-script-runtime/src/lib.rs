//! Native task completion and scheduling for ahead-of-time compiled state
//! machines. Ready-only compiler elision is independent of the pending path.

mod cancellation;
mod cancellation_links;
mod channel;
mod completion;
mod countdown;
mod deadline;
mod delay_cancellation;
mod error;
mod join;
mod parallel_batch;
mod plan;
mod publication;
mod scheduler;
mod semaphore;
mod shared;
mod signal;
mod task;
mod time_span;

pub use cancellation::{
    CancellationSource, CancellationToken, CancellationTokenSource, ScriptCancellationSource,
};
pub use channel::{BoundedChannelFullMode, Channel, ChannelReader, ChannelWriter, TryWriteError};
pub use completion::{ScriptCompletionSource, TaskCompletionSource};
pub use countdown::Countdown;
pub use error::{TaskError, TaskStatus};
pub use plan::{DriverPlan, SchedulerPlan};
pub use scheduler::{ScheduledTask, Scheduler};
pub use semaphore::Semaphore;
pub use signal::{Signal, SignalReset};
pub use task::{Task, TaskCompletionFuture, TaskFuture, TaskOutcome, TaskValueFuture};
pub use time_span::TimeSpan;
