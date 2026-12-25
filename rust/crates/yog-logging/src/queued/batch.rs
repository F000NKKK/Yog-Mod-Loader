use super::accounting::Reservation;

pub(super) struct ReservedEvent<E> {
    pub event: E,
    pub reservation: Reservation,
}

/// The consumer reuses one contiguous buffer, and releases a whole batch's
/// reservations with one atomic subtraction after a successful write.
pub(super) struct Batch<E> {
    entries: Vec<E>,
    permit: Option<Reservation>,
}

impl<E> Default for Batch<E> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            permit: None,
        }
    }
}

impl<E> Batch<E> {
    pub(super) fn push(&mut self, event: ReservedEvent<E>) {
        self.entries.push(event.event);
        if let Some(permit) = &mut self.permit {
            permit.absorb(event.reservation);
        } else {
            self.permit = Some(event.reservation);
        }
    }

    pub(super) fn entries(&self) -> &[E] {
        &self.entries
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.permit = None;
    }
}
