use std::{any::Any, fmt};
use yog_sync::Arc;

/// A terminal task failure, shared by every observer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TaskError {
    /// The producer or scheduled state machine was cancelled.
    Cancelled,
    /// Its completion source disappeared before setting an outcome.
    Abandoned,
    /// The task failed; an unwind payload is converted at the scheduler boundary.
    Fault(Arc<str>),
}

impl TaskError {
    /// Creates a shared failure message.
    #[must_use]
    pub fn fault(message: impl Into<Arc<str>>) -> Self {
        Self::Fault(message.into())
    }

    // Convert the original unwind before running its destructor. A second
    // arbitrary panic must not replace the scheduled task's outcome.
    pub(crate) fn from_panic(payload: Box<dyn Any + Send>) -> Self {
        let message = if let Some(message) = payload.downcast_ref::<String>() {
            Arc::from(message.as_str())
        } else if let Some(message) = payload.downcast_ref::<&str>() {
            Arc::from(*message)
        } else {
            Arc::from("non-string panic payload")
        };
        crate::publication::discard_panic_payload(payload);
        Self::Fault(message)
    }
}

impl fmt::Display for TaskError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => out.write_str("task cancelled"),
            Self::Abandoned => out.write_str("task completion source abandoned"),
            Self::Fault(message) => out.write_str(message),
        }
    }
}

impl std::error::Error for TaskError {}

/// Nonblocking state observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskStatus {
    Pending,
    Succeeded,
    Faulted,
    Cancelled,
}

impl TaskStatus {
    pub(crate) fn outcome<T>(outcome: &crate::TaskOutcome<T>) -> Self {
        match outcome {
            Ok(_) => Self::Succeeded,
            Err(TaskError::Cancelled) => Self::Cancelled,
            Err(_) => Self::Faulted,
        }
    }
}
