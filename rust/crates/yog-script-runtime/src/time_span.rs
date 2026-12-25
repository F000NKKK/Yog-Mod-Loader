//! The native timer boundary preserves TimeSpan's exact 100 ns ticks.

use std::time::Duration;

use crate::TaskError;

/// A System.TimeSpan value at a native task boundary. Its representation
/// is identical to the bundled API's signed 100 ns tick count.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeSpan {
    ticks: i64,
}

impl TimeSpan {
    pub const fn from_ticks(ticks: i64) -> Self {
        Self { ticks }
    }

    pub const fn ticks(self) -> i64 {
        self.ticks
    }

    pub(crate) fn delay(self) -> Duration {
        // The JVM non-cancellable overload delegates through TotalSeconds.
        #[expect(
            clippy::cast_precision_loss,
            reason = "match JVM TotalSeconds conversion"
        )]
        let seconds = self.ticks as f64 / 10_000_000.0;
        seconds_delay(seconds)
    }

    pub(crate) fn cancellable_delay(self) -> Result<Duration, TaskError> {
        // The JVM cancellable overload multiplies exact ticks, not double.
        let nanos = self
            .ticks
            .checked_mul(100)
            .ok_or_else(|| TaskError::fault("cancellable TimeSpan delay overflow"))?;
        let nanos =
            u64::try_from(nanos).map_err(|_| TaskError::fault("invalid cancellable delay"))?;
        Ok(Duration::from_nanos(nanos))
    }
}

/// Java Math.round saturates outside i64 and maps NaN to zero. Negative
/// scheduled-executor delays mean an immediate (still scheduled) timer.
pub(crate) fn seconds_delay(seconds: f64) -> Duration {
    rounded_duration(seconds * 1e9)
}

fn rounded_duration(nanos: f64) -> Duration {
    // Rust's saturating f64 -> i64 cast also maps NaN to zero.
    // Negative rounded values cannot schedule a positive delay.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "match JVM rounded and clamped duration"
    )]
    let rounded = nanos.round() as i64;
    Duration::from_nanos(u64::try_from(rounded).unwrap_or(0))
}

pub(crate) fn cancellable_seconds_delay(seconds: f64) -> Result<Duration, TaskError> {
    let nanos = seconds * 1e9;
    if !nanos.is_finite() || !(0.0..9_223_372_036_854_775_808.0).contains(&nanos) {
        return Err(TaskError::fault("invalid cancellable delay"));
    }
    Ok(rounded_duration(nanos))
}

#[cfg(test)]
mod tests;
