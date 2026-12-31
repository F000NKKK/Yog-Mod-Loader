//! One synchronized storage location for an owned native class instance.
//! Every exported view borrows the same instance and never copies its state.

use std::{cell::Cell, sync::Mutex};

thread_local! {
    static ACCESSING_OBJECT: Cell<bool> = const { Cell::new(false) };
}

struct AccessScope(bool);

impl AccessScope {
    fn enter() -> Self {
        Self(ACCESSING_OBJECT.with(|active| active.replace(true)))
    }
}

impl Drop for AccessScope {
    fn drop(&mut self) {
        ACCESSING_OBJECT.with(|active| active.set(self.0));
    }
}

/// Private generator storage for a synchronous mutable native class. The
/// allocation of the containing Arc, not a particular interface, owns identity.
/// Ordinary concurrent calls wait for access. Nested calls never wait on a
/// busy object, including recursion into the same allocation. This is not a
/// scheduler for asynchronous methods or callbacks across the host boundary.
#[doc(hidden)]
pub struct ObjectCell<T>(Mutex<T>);

impl<T> ObjectCell<T> {
    pub const fn new(value: T) -> Self {
        Self(Mutex::new(value))
    }

    pub(super) fn access<R>(&self, invoke: impl FnOnce(&mut T) -> R) -> Option<R> {
        let scope = AccessScope::enter();
        let mut value = if scope.0 {
            self.0.try_lock().ok()?
        } else {
            self.0.lock().ok()?
        };
        Some(invoke(&mut value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::Barrier,
    };

    #[test]
    fn same_instance_nested_access_refuses_without_poisoning() {
        let cell = ObjectCell::new(0);
        assert_eq!(
            cell.access(|value| {
                *value += 1;
                assert_eq!(cell.access(|_| ()), None);
                *value
            }),
            Some(1)
        );
        assert_eq!(cell.access(|value| *value), Some(1));
    }

    #[test]
    fn nested_access_does_not_deadlock_two_instances() {
        let a = ObjectCell::new(1);
        let b = ObjectCell::new(2);
        let barrier = Barrier::new(2);
        std::thread::scope(|scope| {
            for (first, second) in [(&a, &b), (&b, &a)] {
                let barrier = &barrier;
                scope.spawn(move || {
                    first
                        .access(|_| {
                            barrier.wait();
                            assert_eq!(second.access(|_| ()), None);
                            barrier.wait();
                        })
                        .unwrap()
                });
            }
        });
        assert_eq!(a.access(|_| b.access(|value| *value)), Some(Some(2)));
    }

    #[test]
    fn panic_disables_only_the_poisoned_instance_and_restores_access_scope() {
        let a = ObjectCell::new(0);
        let b = ObjectCell::new(2);
        assert!(catch_unwind(AssertUnwindSafe(|| a.access(|_| panic!("test")))).is_err());
        assert!(!ACCESSING_OBJECT.with(Cell::get));
        assert_eq!(a.access(|_| ()), None);
        assert_eq!(b.access(|value| *value), Some(2));
    }
}
