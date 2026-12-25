use yog_sync::Arc;

use super::{LogEvent, LogPayload, QueueWrite, QueuedLogger, SelectedFilter};
use crate::Level;

/// Suppression is not overload loss and consumes no queue capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilteredWrite {
    Filtered,
    Queue(QueueWrite),
}

/// A provider/category binding with the selected filter. It shares the
/// original queue's capacity, worker, flush and shutdown.
#[derive(Clone)]
pub struct CategoryLogger {
    queue: QueuedLogger,
    provider: Arc<str>,
    category: Arc<str>,
    filter: SelectedFilter,
}

impl CategoryLogger {
    pub(super) fn new(
        queue: QueuedLogger,
        provider: Arc<str>,
        category: Arc<str>,
        filter: SelectedFilter,
    ) -> Self {
        Self {
            queue,
            provider,
            category,
            filter,
        }
    }

    #[must_use]
    #[inline]
    pub fn is_enabled(&self, level: Level) -> bool {
        self.filter
            .allows(&self.provider, &self.category, level.into())
    }

    /// Filter first, then reserve capacity, then capture the payload.
    /// Disabled entries do not run the formatter, touch the queue or count
    /// as dropped. A selected predicate may itself execute user code.
    #[inline]
    pub fn try_log_with(
        &self,
        level: Level,
        capture: impl FnOnce() -> LogPayload,
    ) -> FilteredWrite {
        if !self.is_enabled(level) {
            return FilteredWrite::Filtered;
        }
        FilteredWrite::Queue(self.queue.try_log_with(|| {
            let payload = capture();
            LogEvent {
                level,
                category: self.category.to_string(),
                event_id: payload.event_id,
                message: payload.message,
                error: payload.error,
            }
        }))
    }
}
