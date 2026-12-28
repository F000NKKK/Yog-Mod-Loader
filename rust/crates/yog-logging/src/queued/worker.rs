use std::{
    future::Future,
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind},
};
use tokio::sync::mpsc::{UnboundedReceiver, error::TryRecvError};
use yog_script_runtime::{TaskCompletionSource, TaskError};
use yog_sync::Arc;

use super::{
    LogEvent,
    accounting::Accounting,
    batch::{Batch, ReservedEvent},
    target_guard::TargetGuard,
};

/// An explicitly configured target. Borrowed batches remain valid through
/// the returned future; static dispatch avoids boxing a future per event.
pub trait LogTarget<E = LogEvent>: Send + 'static {
    /// Write every event in the batch in order. A failure is terminal.
    /// # Errors
    /// The target could not complete its write.
    fn write_batch(&mut self, entries: &[E]) -> impl Future<Output = Result<(), TaskError>> + Send;

    /// Commit previously written entries held in a target's own buffer.
    /// The default suits unbuffered targets. Called only on the worker, at
    /// an ordered flush barrier and once after the final drain.
    /// # Errors
    /// A target could not flush its buffered output.
    fn flush(&mut self) -> impl Future<Output = Result<(), TaskError>> + Send {
        async { Ok(()) }
    }
}

pub(super) enum Work<E> {
    Event(ReservedEvent<E>),
    Flush(TaskCompletionSource<()>),
    Close,
}

pub(super) struct Worker<T, E> {
    target: T,
    accounting: Arc<Accounting>,
    receiver: UnboundedReceiver<Work<E>>,
    batch_size: NonZeroUsize,
    batch: Batch<E>,
}

impl<T: LogTarget<E>, E: Send + 'static> Worker<T, E> {
    pub(super) fn new(
        target: T,
        accounting: Arc<Accounting>,
        receiver: UnboundedReceiver<Work<E>>,
        batch_size: NonZeroUsize,
    ) -> Self {
        Self {
            target,
            accounting,
            receiver,
            batch_size,
            batch: Batch::default(),
        }
    }

    pub(super) async fn run(mut self) -> Result<(), TaskError> {
        while let Some(work) = self.receiver.recv().await {
            match work {
                Work::Event(event) => self.write_available(event).await?,
                Work::Flush(marker) => self.flush_marker(marker).await?,
                Work::Close => self.receiver.close(),
            }
        }
        self.flush_target().await
    }

    async fn flush_target(&mut self) -> Result<(), TaskError> {
        TargetGuard::new(&self.accounting)
            .invoke(|| self.target.flush())
            .await
    }

    async fn flush_marker(&mut self, marker: TaskCompletionSource<()>) -> Result<(), TaskError> {
        self.flush_target().await?;
        // The target has successfully committed this barrier. A caller-owned
        // executor may panic while waking its observer; that must not turn
        // successful target I/O into a terminal writer failure.
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| marker.try_set_result(()))) {
            // The panic hook has already reported the callback failure. Even
            // an arbitrary panic payload's destructor must not fault the drain.
            if let Err(drop_panic) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                std::mem::forget(drop_panic);
            }
        }
        Ok(())
    }

    async fn write_available(&mut self, first: ReservedEvent<E>) -> Result<(), TaskError> {
        self.batch.push(first);
        let barrier = self.gather();
        TargetGuard::new(&self.accounting)
            .invoke(|| self.target.write_batch(self.batch.entries()))
            .await?;
        self.batch.clear();
        if let Some(marker) = barrier {
            self.flush_marker(marker).await?;
        }
        Ok(())
    }

    /// Take immediately available events, but never cross a flush barrier.
    /// Close stops new sends; all accepted work is still drained.
    fn gather(&mut self) -> Option<TaskCompletionSource<()>> {
        while self.batch.entries().len() < self.batch_size.get() {
            match self.receiver.try_recv() {
                Ok(Work::Event(event)) => self.batch.push(event),
                Ok(Work::Flush(marker)) => return Some(marker),
                Ok(Work::Close) => {
                    self.receiver.close();
                    break;
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        None
    }
}
