//! A detached batch of already committed completions. A callback panic must
//! not prevent later authorities in the same transition from being settled.

use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};

#[derive(Default)]
pub(crate) struct Publication {
    failure: Option<Box<dyn Any + Send>>,
}

impl Publication {
    pub(crate) fn run(&mut self, action: impl FnOnce()) {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(action)) {
            if self.failure.is_none() {
                self.failure = Some(payload);
            } else {
                discard_panic_payload(payload);
            }
        }
    }

    pub(crate) fn finish(self) {
        if let Some(payload) = self.failure {
            if std::thread::panicking() {
                discard_panic_payload(payload);
            } else {
                resume_unwind(payload);
            }
        }
    }
}

/// Drop an arbitrary caught unwind payload without replacing the original fault.
pub(crate) fn discard_panic_payload(payload: Box<dyn Any + Send>) {
    // A custom panic payload can itself panic on drop. Preserve the earlier
    // failure and avoid recursively dropping a second arbitrary payload.
    if let Err(nested) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
        std::mem::forget(nested);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::panic_any;

    struct PanickingPayload;

    impl Drop for PanickingPayload {
        fn drop(&mut self) {
            panic!("payload destructor");
        }
    }

    #[test]
    fn discarded_panic_payload_cannot_interrupt_the_remaining_publication() {
        let mut healthy = false;
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let mut publication = Publication::default();
            publication.run(|| panic!("first callback"));
            publication.run(|| panic_any(PanickingPayload));
            publication.run(|| healthy = true);
            publication.finish();
        }))
        .unwrap_err();
        assert!(healthy);
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"first callback"));
    }
}
