//! An unwind payload owned by the DI boundary. Suppressed payloads can
//! contain user destructors and must not interrupt a cleanup or wake batch.
use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};

pub(crate) struct CaughtPanic {
    payload: Option<Box<dyn Any + Send>>,
}

impl CaughtPanic {
    pub(crate) fn new(payload: Box<dyn Any + Send>) -> Self {
        Self {
            payload: Some(payload),
        }
    }

    pub(crate) fn message(&self) -> &str {
        let payload = self
            .payload
            .as_deref()
            .expect("caught unwind has a payload");
        payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("non-string panic payload")
    }

    pub(crate) fn resume(mut self) -> ! {
        resume_unwind(self.payload.take().expect("caught unwind has a payload"))
    }
}

impl Drop for CaughtPanic {
    fn drop(&mut self) {
        if let Some(payload) = self.payload.take()
            && let Err(nested) = catch_unwind(AssertUnwindSafe(|| drop(payload)))
        {
            // Dropping another arbitrary payload can itself panic. Preserve
            // the first unwind and do not recursively enter user destructors.
            std::mem::forget(nested);
        }
    }
}
