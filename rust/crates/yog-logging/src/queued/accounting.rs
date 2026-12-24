//! Admission counts buffered and in-flight events, not flush markers.

use std::{
    num::NonZeroUsize,
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};
use yog_sync::Arc;

use super::QueueWrite;

pub(super) struct Accounting {
    capacity: NonZeroUsize,
    used: AtomicUsize,
    dropped: AtomicU64,
    closing: AtomicBool,
}

impl Accounting {
    pub(super) fn new(capacity: NonZeroUsize) -> Self {
        Self {
            capacity,
            used: AtomicUsize::new(0),
            dropped: AtomicU64::new(0),
            closing: AtomicBool::new(false),
        }
    }

    pub(super) fn reserve(self: &Arc<Self>) -> Result<Reservation, QueueWrite> {
        if self.is_closing() {
            return Err(QueueWrite::Closed);
        }
        let admitted = self
            .used
            .try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                (used < self.capacity.get()).then(|| used + 1)
            });
        if admitted.is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return Err(QueueWrite::Full);
        }
        Ok(Reservation {
            owner: Arc::clone(self),
            count: 1,
        })
    }

    pub(super) fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    pub(super) fn close(&self) -> bool {
        !self.closing.swap(true, Ordering::AcqRel)
    }

    pub(super) fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    pub(super) fn used(&self) -> usize {
        self.used.load(Ordering::Acquire)
    }
}

/// A permit is released on every exit path, even if a target panics or the
/// executor drops the worker. A batch can combine its permits without
/// repeated counter updates.
pub(super) struct Reservation {
    owner: Arc<Accounting>,
    count: usize,
}

impl Reservation {
    pub(super) fn absorb(&mut self, mut other: Self) {
        debug_assert!(Arc::ptr_eq(&self.owner, &other.owner));
        self.count += other.count;
        other.count = 0;
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if self.count != 0 {
            self.owner.used.fetch_sub(self.count, Ordering::AcqRel);
        }
    }
}
