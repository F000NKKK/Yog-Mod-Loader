//! Many-producer, many-consumer channels backed by the existing runtime's
//! in-memory wakeups. No execution task is needed for an awaited operation.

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

impl<T> Channel<T> {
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
