//! Yog logging — lightweight logging macros with a consistent `[yog]` format.
//!
//! The macros submit to a process-owned asynchronous queue. Formatting is
//! deferred until admission, and destination I/O runs outside the producer.
//! A game mod forwards through its host rather than creating a worker.
//!
//! ```
//! yog_logging::info!("loaded {} mods", 3);
//! yog_logging::warn!("slow tick: {}ms", 51);
//! yog_logging::error!("failed: {}", "boom");
//! ```

pub mod game;
mod global;
pub mod queued;
pub use global::{ProcessLog, ProcessLogError, install_current, set_forwarder};

/// Severity of a log record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Level {
    Info = 0,
    Warn = 1,
    Error = 2,
}

impl Level {
    /// The level a host passes as a number ([`Level`] as `u32`); unknown
    /// numbers are errors, so nothing is quieter than it was meant to be.
    pub const fn from_u32(n: u32) -> Level {
        match n {
            0 => Level::Info,
            1 => Level::Warn,
            _ => Level::Error,
        }
    }
}

/// A process-owned log destination. Standalone applications install it on
/// their existing scheduler; game mods install an enqueue-only host forwarder.
pub type Sink = fn(Level, &str);

/// Submit a record. The producer never performs destination I/O.
#[doc(hidden)]
#[inline]
pub fn log(level: Level, args: std::fmt::Arguments<'_>) {
    global::submit(level, args);
}

/// Log at INFO level.
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {
        $crate::log($crate::Level::Info, ::core::format_args!($($arg)*))
    };
}

/// Log at WARN level.
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => {
        $crate::log($crate::Level::Warn, ::core::format_args!($($arg)*))
    };
}

/// Log at ERROR level.
#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => {
        $crate::log($crate::Level::Error, ::core::format_args!($($arg)*))
    };
}
