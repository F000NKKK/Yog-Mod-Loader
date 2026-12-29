//! The mod itself: its entry point and registration hub, the tasks it
//! schedules, the data it keeps.

mod generation_services;
pub(crate) mod lifecycle;
pub(crate) mod registry;
pub(crate) mod scheduler;
pub mod storage;
