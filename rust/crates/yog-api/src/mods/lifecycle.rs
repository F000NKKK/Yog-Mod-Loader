//! Native generation ownership. The host drains its admitted calls and
//! purges all registered pointers before asking this library to tear down.

use std::sync::atomic::{AtomicBool, Ordering};
use yog_sync::Mutex;

type Capture = Box<dyn Send + Sync>;

struct Captures(Mutex<Option<Vec<Option<Capture>>>>);

impl Captures {
    const fn new() -> Self {
        Self(Mutex::new(Some(Vec::new())))
    }

    fn keep<T: Send + Sync + 'static>(&self, value: T) -> Option<(usize, *mut T)> {
        let mut value = Box::new(value);
        let ptr = std::ptr::from_mut(value.as_mut());
        let mut slot = self.0.lock();
        let captures = slot.as_mut()?;
        let index = captures.len();
        captures.push(Some(value));
        Some((index, ptr))
    }

    fn discard(&self, index: usize) {
        // Drop user captures without holding the arena lock. This is used
        // only if the host refused the pointer and never published it.
        let value = self
            .0
            .lock()
            .as_mut()
            .and_then(|values| values.get_mut(index))
            .and_then(Option::take);
        drop(value);
    }

    fn close(&self) {
        let values = self.0.lock().take();
        drop(values);
    }

    fn is_open(&self) -> bool {
        self.0.lock().is_some()
    }
}

static CAPTURES: Captures = Captures::new();
static STARTED: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);

/// A library generation registers once; duplicate calls are rejected.
#[doc(hidden)]
pub fn __begin_registration() -> bool {
    is_open() && !STARTED.swap(true, Ordering::AcqRel)
}

/// Run mod registration after validating its private DI graph.
#[doc(hidden)]
pub fn __register_services<M: super::registry::Mod>(
    registry: &mut super::registry::Registry,
) -> Result<(), yog_di::Error> {
    super::generation_services::register::<M>(registry)
}

pub(crate) fn is_open() -> bool {
    !STOPPED.load(Ordering::Acquire) && CAPTURES.is_open()
}

pub(crate) fn keep<T: Send + Sync + 'static>(value: T) -> Option<(usize, *mut T)> {
    if !is_open() {
        return None;
    }
    CAPTURES.keep(value)
}

pub(crate) fn discard(index: usize) {
    CAPTURES.discard(index);
}

/// Called by the generated teardown only after the runtime has purged
/// pointers and drained calls. A false result must pin the library.
///
/// # Safety
/// No host call may retain or use any of the registered pointers.
#[doc(hidden)]
pub unsafe fn __teardown<M: super::registry::Mod>() -> bool {
    if STOPPED.swap(true, Ordering::AcqRel) {
        // No second attempt is allowed to turn a failed shutdown into a
        // successful certificate. The runtime calls this exactly once.
        return false;
    }
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if STARTED.load(Ordering::Acquire) && !M::shutdown() {
            return false;
        }
        crate::messages::remote_objects::close_remote_objects();
        crate::__object_store().close();
        CAPTURES.close();
        super::scheduler::clear();
        crate::loot::clear();
        super::generation_services::dispose()
    }));
    matches!(outcome, Ok(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::AtomicUsize};

    struct Count(Arc<AtomicUsize>);
    impl Drop for Count {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn captures_keep_stable_addresses_and_drop_exactly_once() {
        let arena = Captures::new();
        let dropped = Arc::new(AtomicUsize::new(0));
        let (first, address) = arena.keep(Count(dropped.clone())).unwrap();
        for _ in 0..1024 {
            arena.keep([13u8; 64]).unwrap();
        }
        assert!(Arc::ptr_eq(unsafe { &(*address).0 }, &dropped));
        let (rejected, _) = arena.keep(Count(dropped.clone())).unwrap();
        arena.discard(rejected);
        arena.discard(rejected);
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
        assert!(arena.0.lock().as_ref().unwrap()[first].is_some());
        arena.close();
        arena.close();
        assert_eq!(dropped.load(Ordering::Relaxed), 2);
        assert!(arena.keep(Count(dropped.clone())).is_none());
        assert_eq!(dropped.load(Ordering::Relaxed), 3);
    }
}
