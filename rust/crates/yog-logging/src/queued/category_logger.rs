use yog_sync::Arc;

use super::{
    LogEvent, LogLevel, LogPayload, QueueWrite, QueuedLogger, SelectedFilter, StructuredLogEvent,
    StructuredLogPayload,
};
use crate::Level;

/// Suppression is not overload loss and consumes no queue capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilteredWrite {
    Filtered,
    Queue(QueueWrite),
}

/// A provider/category binding with the selected filter. It shares the
/// original queue's capacity, worker, flush and shutdown.
pub struct CategoryLogger<E = LogEvent> {
    queue: QueuedLogger<E>,
    provider: Arc<str>,
    category: Arc<str>,
    filter: SelectedFilter,
}

impl<E> Clone for CategoryLogger<E> {
    fn clone(&self) -> Self {
        Self {
            queue: self.queue.clone(),
            provider: Arc::clone(&self.provider),
            category: Arc::clone(&self.category),
            filter: self.filter.clone(),
        }
    }
}

impl<E> CategoryLogger<E> {
    pub(super) fn new(
        queue: QueuedLogger<E>,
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

    #[inline]
    fn allows(&self, level: LogLevel) -> bool {
        self.filter.allows(&self.provider, &self.category, level)
    }
}

impl CategoryLogger<LogEvent> {
    #[must_use]
    #[inline]
    pub fn is_enabled(&self, level: Level) -> bool {
        self.allows(level.into())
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

impl CategoryLogger<StructuredLogEvent> {
    #[must_use]
    #[inline]
    pub fn is_enabled(&self, level: LogLevel) -> bool {
        self.allows(level)
    }

    /// The full seven-level portable contract. Capture typed fields only
    /// after the shared filter and the shared queue reserve admission.
    #[inline]
    pub fn try_log_with(
        &self,
        level: LogLevel,
        capture: impl FnOnce() -> StructuredLogPayload,
    ) -> FilteredWrite {
        if !self.is_enabled(level) {
            return FilteredWrite::Filtered;
        }
        FilteredWrite::Queue(self.queue.try_log_with(|| {
            let payload = capture();
            StructuredLogEvent {
                level,
                category: Arc::clone(&self.category),
                event_id: payload.event_id,
                message: payload.message,
                error: payload.error,
                template: payload.template,
                fields: payload.fields,
            }
        }))
    }
}
