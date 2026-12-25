use crate::Level;

/// The numerical identity and optional descriptive name of a log event.
#[derive(Debug, Clone)]
pub struct EventId {
    pub id: i32,
    pub name: Option<String>,
}

impl PartialEq for EventId {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for EventId {}

impl std::hash::Hash for EventId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// A detached event captured on its producing thread; no borrowed formatter
/// or mutable application state crosses into the writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEvent {
    pub level: Level,
    pub category: String,
    pub event_id: EventId,
    pub message: String,
    pub error: Option<String>,
}

/// Owned event-specific data captured only after filtering and admission.
/// The category and host severity are supplied by the bound logger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogPayload {
    pub event_id: EventId,
    pub message: String,
    pub error: Option<String>,
}
