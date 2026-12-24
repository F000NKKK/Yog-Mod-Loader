//! Static execution requirements selected by the compiler or host. The
//! dynamic runtime still chooses a worker when each frame becomes ready.

use std::num::NonZeroUsize;

/// Which event drivers a compiled execution plan needs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DriverPlan {
    /// Pure computation and in-memory task/channel wakeups.
    Compute,
    /// Timers and in-memory wakeups, no OS I/O reactor.
    Timers,
    /// OS I/O and in-memory wakeups, no timer driver.
    Io,
    /// Both timer and OS I/O drivers.
    Full,
}

/// The statically chosen worker count and driver requirements. These values
/// can be emitted as constants by a compiler, without claiming external I/O
/// completion or thread assignment are known ahead of time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchedulerPlan {
    pub workers: NonZeroUsize,
    pub drivers: DriverPlan,
}

impl SchedulerPlan {
    #[must_use]
    pub const fn new(workers: NonZeroUsize, drivers: DriverPlan) -> Self {
        Self { workers, drivers }
    }
}
