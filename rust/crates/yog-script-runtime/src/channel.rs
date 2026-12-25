//! Many-producer, many-consumer channels backed by the existing runtime's
//! in-memory wakeups. No execution task is needed for an awaited operation.

mod cancellation;
mod pending;
mod reader;
mod state;
mod writer;

use std::num::NonZeroUsize;

use state::ChannelState;
use yog_sync::Arc;

pub use reader::ChannelReader;
pub use writer::{ChannelWriter, TryWriteError};

/// What a successful write does when the bounded buffer is already full.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BoundedChannelFullMode {
    #[default]
    Wait,
    DropNewest,
    DropOldest,
    DropWrite,
}

/// Owns the initial endpoints. Closing is explicit: cloning or dropping one
/// endpoint does not change the lifetime of the remaining endpoints.
pub struct Channel<T> {
    state: Arc<ChannelState<T>>,
}

impl<T> Clone for Channel<T> {
    fn clone(&self) -> Self {
        Self {
            state: Arc::clone(&self.state),
        }
    }
}

impl<T> Channel<T> {
    /// Checked language-level capacity, preserving the existing host API.
    /// # Errors
    /// The capacity is zero, negative or not representable on the host.
    pub fn create_bounded(
        capacity: i32,
        mode: BoundedChannelFullMode,
    ) -> Result<Self, crate::TaskError> {
        let capacity = usize::try_from(capacity)
            .ok()
            .and_then(NonZeroUsize::new)
            .ok_or_else(|| crate::TaskError::fault("a bounded channel holds at least one item"))?;
        Ok(Self::bounded(capacity, mode))
    }

    #[must_use]
    pub fn bounded(capacity: NonZeroUsize, mode: BoundedChannelFullMode) -> Self {
        Self {
            state: Arc::new(ChannelState::new(Some(capacity), mode)),
        }
    }

    #[must_use]
    pub fn unbounded() -> Self {
        Self {
            state: Arc::new(ChannelState::new(None, BoundedChannelFullMode::Wait)),
        }
    }

    #[must_use]
    pub fn reader(&self) -> ChannelReader<T> {
        ChannelReader::new(Arc::clone(&self.state))
    }

    #[must_use]
    pub fn writer(&self) -> ChannelWriter<T> {
        ChannelWriter::new(Arc::clone(&self.state))
    }
}
