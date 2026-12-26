use yog_sync::Arc;

use super::state::ChannelState;
use crate::{CancellationToken, Task, TaskError};

/// A failed immediate write returns ownership of the original item.
#[derive(Debug, Eq, PartialEq)]
pub enum TryWriteError<T> {
    Full(T),
    Closed(T),
}

/// A cloned endpoint shares the single admission and buffer order.
pub struct ChannelWriter<T> {
    state: Arc<ChannelState<T>>,
}

impl<T> Clone for ChannelWriter<T> {
    fn clone(&self) -> Self {
        Self::new(Arc::clone(&self.state))
    }
}

impl<T> ChannelWriter<T> {
    pub(super) fn new(state: Arc<ChannelState<T>>) -> Self {
        Self { state }
    }

    /// The selected full mode decides whether a full write is accepted or
    /// discarded. A failed operation retains the item for the caller.
    ///
    /// # Errors
    /// Closed channel, or full Wait-mode buffer.
    pub fn try_write(&self, item: T) -> Result<(), TryWriteError<T>> {
        self.state.try_write(item)
    }

    /// Eager, repeatably observable send. A full Wait-mode buffer queues
    /// the item with its completion authority until capacity is available
    /// or the channel closes. Dropping an observer never cancels the send.
    #[must_use]
    pub fn write_task(&self, item: T) -> Task<()> {
        self.state.write_task(item)
    }

    /// Eager cancellation-aware send. Once admitted, the value cannot be
    /// revoked by cancellation; a still-queued value is removed and dropped.
    #[must_use]
    pub fn write_task_cancellable(&self, item: T, token: &CancellationToken) -> Task<()>
    where
        T: Send + Sync + 'static,
    {
        self.state.write_task_cancellable(item, token)
    }

    /// Close admission, waking readers and blocked writers. Accepted items
    /// remain readable; closure does not admit previously blocked writes.
    pub fn complete(&self) -> bool {
        self.state.complete()
    }

    /// Fused awaitable send: owns the value until it is admitted. No
    /// scheduler task is created for a wait and no worker thread is parked.
    ///
    /// # Errors
    /// The channel completed before accepting the item.
    pub async fn write(&self, mut item: T) -> Result<(), TaskError> {
        loop {
            let changed = self.state.writable.notified();
            match self.try_write(item) {
                Ok(()) => return Ok(()),
                Err(TryWriteError::Closed(_)) => {
                    return Err(TaskError::fault("the channel is completed"));
                }
                Err(TryWriteError::Full(value)) => item = value,
            }
            changed.await;
        }
    }

    /// Cancellation wins when ready in the same poll. A suspended cancelled
    /// send drops its still-owned item; an already accepted send is not undone.
    ///
    /// # Errors
    /// Cancellation or the channel completed before admission.
    pub async fn write_cancellable(
        &self,
        item: T,
        token: &CancellationToken,
    ) -> Result<(), TaskError> {
        token.race(self.write(item)).await
    }
}
