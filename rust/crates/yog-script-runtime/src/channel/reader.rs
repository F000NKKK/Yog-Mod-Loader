use yog_sync::Arc;

use super::state::{ChannelState, Read};
use crate::{CancellationToken, Task, TaskError};

/// A cloned endpoint competes for the next value; it does not duplicate it.
pub struct ChannelReader<T> {
    state: Arc<ChannelState<T>>,
}

impl<T> Clone for ChannelReader<T> {
    fn clone(&self) -> Self {
        Self::new(Arc::clone(&self.state))
    }
}

impl<T> ChannelReader<T> {
    pub(super) fn new(state: Arc<ChannelState<T>>) -> Self {
        Self { state }
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.state.count()
    }

    #[must_use]
    pub fn completion(&self) -> Task<()> {
        self.state.completion()
    }

    /// Returns only an immediately available item.
    pub fn try_read(&self) -> Option<T> {
        match self.state.read() {
            Read::Item(item) => Some(item),
            Read::Closed | Read::Empty => None,
            Read::Pending(..) | Read::Cancelled => unreachable!("immediate read cannot register"),
        }
    }

    /// Eager, repeatably observable receive. A pending operation belongs
    /// to the channel and consumes its item on admission, independently
    /// of whether any observer is waiting. It requires no worker task.
    #[must_use]
    pub fn read_task(&self) -> Task<T> {
        self.state.read_task()
    }

    /// Eager readiness observation. Does not reserve or consume an item.
    #[must_use]
    pub fn wait_to_read_task(&self) -> Task<bool> {
        self.state.wait_to_read_task()
    }

    /// Eager cancellation-aware receive. Only the admission winner can
    /// consume the value; dropping a Task observer does not cancel it.
    #[must_use]
    pub fn read_task_cancellable(&self, token: &CancellationToken) -> Task<T>
    where
        T: Send + Sync + 'static,
    {
        self.state.read_task_cancellable(token)
    }

    /// Eager cancellable readiness, without reserving any item.
    #[must_use]
    pub fn wait_to_read_task_cancellable(&self, token: &CancellationToken) -> Task<bool>
    where
        T: Send + Sync + 'static,
    {
        self.state.wait_to_read_task_cancellable(token)
    }

    /// A fused awaitable receive: None means closed and fully drained.
    /// Dropping the suspended future leaves all queued items intact.
    pub async fn read_next(&self) -> Option<T> {
        loop {
            let changed = self.state.readable.notified();
            match self.state.read() {
                Read::Item(item) => return Some(item),
                Read::Closed => return None,
                Read::Empty => changed.await,
                Read::Pending(..) | Read::Cancelled => {
                    unreachable!("fused read cannot register a task")
                }
            }
        }
    }

    /// Fused enumeration with cancellation. Cancellation wins before a
    /// receive is polled; a suspended receive owns no queued item.
    ///
    /// # Errors
    /// The observed token was cancelled.
    pub async fn read_next_cancellable(
        &self,
        token: &CancellationToken,
    ) -> Result<Option<T>, TaskError> {
        token.race(async { Ok(self.read_next().await) }).await
    }

    /// Wait for a value without consuming it. Another reader may win the item.
    pub async fn wait_to_read(&self) -> bool {
        loop {
            let changed = self.state.readable.notified();
            if let Some(ready) = self.state.ready() {
                return ready;
            }
            changed.await;
        }
    }

    /// # Errors
    /// The channel has completed and has no more values.
    pub async fn read(&self) -> Result<T, TaskError> {
        self.read_next()
            .await
            .ok_or_else(|| TaskError::fault("the channel is completed and read"))
    }

    /// # Errors
    /// Cancellation or a completed and drained channel.
    pub async fn read_cancellable(&self, token: &CancellationToken) -> Result<T, TaskError> {
        token.race(self.read()).await
    }

    /// # Errors
    /// Cancellation; no item is consumed by this observation.
    pub async fn wait_to_read_cancellable(
        &self,
        token: &CancellationToken,
    ) -> Result<bool, TaskError> {
        token.race(async { Ok(self.wait_to_read().await) }).await
    }
}
