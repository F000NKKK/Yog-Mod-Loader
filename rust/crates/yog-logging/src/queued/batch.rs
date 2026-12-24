use super::{LogEvent, accounting::Reservation};

pub(super) struct ReservedEvent {
    pub event: LogEvent,
    pub reservation: Reservation,
}

/// The consumer reuses one contiguous buffer, and releases a whole batch's
/// reservations with one atomic subtraction after a successful write.
#[derive(Default)]
pub(super) struct Batch {
    entries: Vec<LogEvent>,
    permit: Option<Reservation>,
}

impl Batch {
    pub(super) fn push(&mut self, event: ReservedEvent) {
        self.entries.push(event.event);
        if let Some(permit) = &mut self.permit {
            permit.absorb(event.reservation);
        } else {
            self.permit = Some(event.reservation);
        }
    }

    pub(super) fn entries(&self) -> &[LogEvent] {
        &self.entries
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.permit = None;
    }
}
