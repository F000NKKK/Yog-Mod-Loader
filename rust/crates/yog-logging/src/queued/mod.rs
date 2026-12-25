//! Opt-in buffered targets, scheduled on a caller-owned Yog worker pool.
//! The existing synchronous macros and installed host sink are unchanged.

mod accounting;
mod batch;
mod category_logger;
mod event;
mod filter;
mod logger;
mod worker;

pub use category_logger::{CategoryLogger, FilteredWrite};
pub use event::{EventId, LogEvent, LogPayload};
pub use filter::{
    InvalidCategoryPattern, LogLevel, LoggerFilterOptions, LoggerFilterRule, SelectedFilter,
};
pub use logger::{QueueConfigError, QueueWrite, QueuedLogger};
pub use worker::LogTarget;
