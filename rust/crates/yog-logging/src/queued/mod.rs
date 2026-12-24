//! Opt-in buffered targets, scheduled on a caller-owned Yog worker pool.
//! The existing synchronous macros and installed host sink are unchanged.

mod accounting;
mod batch;
mod event;
mod logger;
mod worker;

pub use event::{EventId, LogEvent};
pub use logger::{QueueConfigError, QueueWrite, QueuedLogger};
pub use worker::LogTarget;
