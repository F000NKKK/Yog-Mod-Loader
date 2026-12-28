//! A cancellation-safe asynchronous lifetime slot. A reservation owns the
//! activation, never the state lock; waiting callers are woken on completion,
//! failure, panic or cancellation of the activating future. Executor waker
//! clone, drop and wake callbacks always run outside the slot lock.

use std::{
    future::Future,
    marker::PhantomData,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    task::{Context, Poll, Waker},
};

use yog_sync::Mutex;

use crate::{Arc, Error, caught_panic::CaughtPanic, graph::Erased};

#[derive(Default)]
struct State {
    value: Option<Erased>,
    activating: bool,
    waiters: Vec<WaiterSlot>,
    // Intrusive free list: reuse a cancelled slot in constant time without
    // another allocation or a scan of all active waiters.
    vacant: Option<usize>,
    registered: usize,
}

/// A signalled waiter keeps its reservation until it polls or drops.
enum WaiterSlot {
    Vacant(Option<usize>),
    Registered(Option<Waker>),
}

impl WaiterSlot {
    fn take_waker(&mut self) -> Option<Waker> {
        match self {
            Self::Vacant(_) => None,
            Self::Registered(waker) => waker.take(),
        }
    }
}

#[derive(Default)]
pub(crate) struct AsyncSlot {
    state: Mutex<State>,
}

pub(crate) enum Claim<'a, T: ?Sized> {
    Cached(Option<Arc<T>>),
    Activate(Activation<'a>),
}

impl AsyncSlot {
    pub(crate) fn claim<T: ?Sized + Send + Sync + 'static>(
        &self,
    ) -> impl Future<Output = Claim<'_, T>> + Send + '_ {
        Waiting {
            slot: self,
            index: None,
            service: PhantomData,
        }
    }

    pub(crate) fn take(&mut self) -> Option<Erased> {
        self.state.get_mut().value.take()
    }

    fn complete(&self, value: Option<Erased>) {
        let (retired, wakers) = {
            let mut state = self.state.lock();
            state.value = value;
            state.activating = false;
            if state.value.is_some() {
                // Publication is permanent: no existing waiter can register
                // again. Retire the entire backing allocation in one move.
                state.vacant = None;
                state.registered = 0;
                (std::mem::take(&mut state.waiters), Vec::new())
            } else {
                // A failed activation can be retried by an existing waiter.
                // Keep its slot identity but take its current notification.
                let wakers = state
                    .waiters
                    .iter_mut()
                    .filter_map(WaiterSlot::take_waker)
                    .collect::<Vec<_>>();
                (Vec::new(), wakers)
            }
        };
        // Wake outside the lock: a custom executor may poll immediately.
        // One panicking executor must not strand unrelated waiters whose
        // notifications were already removed from the state.
        let mut first_panic = None;
        for waker in retired
            .into_iter()
            .filter_map(|mut slot| slot.take_waker())
            .chain(wakers)
        {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| waker.wake())) {
                if first_panic.is_none() {
                    first_panic = Some(CaughtPanic::new(payload));
                } else {
                    drop(CaughtPanic::new(payload));
                }
            }
        }
        // Keep the original panic behavior after notifying every waiter.
        // During activation Drop while unwinding, the original factory panic
        // takes precedence over a second panic from an executor callback.
        if let Some(payload) = first_panic
            && !std::thread::panicking()
        {
            payload.resume();
        }
    }
}

struct Waiting<'a, T: ?Sized> {
    slot: &'a AsyncSlot,
    index: Option<usize>,
    service: PhantomData<fn() -> Arc<T>>,
}

impl State {
    fn insert_waiter(&mut self, waker: Waker) -> usize {
        let registered = WaiterSlot::Registered(Some(waker));
        let index = if let Some(index) = self.vacant {
            let WaiterSlot::Vacant(next) = self.waiters[index] else {
                unreachable!("vacant waiter list must contain vacant slots");
            };
            self.vacant = next;
            self.waiters[index] = registered;
            index
        } else {
            let index = self.waiters.len();
            self.waiters.push(registered);
            index
        };
        self.registered += 1;
        index
    }

    fn remove_waiter(&mut self, index: usize) -> Option<Waker> {
        let mut removed =
            std::mem::replace(&mut self.waiters[index], WaiterSlot::Vacant(self.vacant));
        self.vacant = Some(index);
        self.registered -= 1;
        if self.registered == 0 {
            self.waiters.clear();
            self.vacant = None;
        }
        removed.take_waker()
    }
}

impl<T: ?Sized> Waiting<'_, T> {
    fn unregister(&mut self, state: &mut State) -> Option<Waker> {
        let index = self.index.take()?;
        // A successful publication retires every token at once. Polling or
        // dropping a previously registered future must not index that buffer.
        if state.value.is_some() {
            return None;
        }
        state.remove_waiter(index)
    }

    fn needs_registration(&self, state: &State, waker: &Waker) -> bool {
        self.index.is_none_or(|index| match &state.waiters[index] {
            WaiterSlot::Registered(previous) => {
                previous.as_ref().is_none_or(|old| !old.will_wake(waker))
            }
            WaiterSlot::Vacant(_) => unreachable!("a waiting future owns its registered slot"),
        })
    }

    fn register(&mut self, state: &mut State, waker: Waker) -> Option<Waker> {
        if let Some(index) = self.index {
            let WaiterSlot::Registered(previous) = &mut state.waiters[index] else {
                unreachable!("a waiting future owns its registered slot");
            };
            previous.replace(waker)
        } else {
            self.index = Some(state.insert_waiter(waker));
            None
        }
    }
}

impl<'a, T: ?Sized + Send + Sync + 'static> Future for Waiting<'a, T> {
    type Output = Claim<'a, T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let slot = self.slot;
        let mut prepared = None;
        loop {
            let mut state = slot.state.lock();
            let (result, retired) = if let Some(value) = state.value.as_ref() {
                // Copy the actual service owner, not the erased wrapper.
                let typed = value.downcast_ref::<Arc<T>>().cloned();
                (
                    Poll::Ready(Claim::Cached(typed)),
                    self.unregister(&mut state),
                )
            } else if !state.activating {
                state.activating = true;
                (
                    Poll::Ready(Claim::Activate(Activation { slot: Some(slot) })),
                    self.unregister(&mut state),
                )
            } else if !self.needs_registration(&state, cx.waker()) {
                (Poll::Pending, None)
            } else if let Some(waker) = prepared.take() {
                (Poll::Pending, self.register(&mut state, waker))
            } else {
                // A custom clone can run arbitrary executor code. Recheck
                // the activation after cloning, so publication or cancellation
                // during this unlocked interval cannot lose a notification.
                drop(state);
                prepared = Some(cx.waker().clone());
                continue;
            };
            drop(state);
            drop(retired);
            return result;
        }
    }
}

impl<T: ?Sized> Drop for Waiting<'_, T> {
    fn drop(&mut self) {
        if self.index.is_some() {
            let slot = self.slot;
            let retired = self.unregister(&mut slot.state.lock());
            drop(retired);
        }
    }
}

/// A dropped activation is not a cached failure. Release the reservation so
/// another waiter can retry on its own executor without a leaked lock.
pub(crate) struct Activation<'a> {
    slot: Option<&'a AsyncSlot>,
}

impl Activation<'_> {
    pub(crate) fn publish(mut self, result: Result<Erased, Error>) -> Result<Erased, Error> {
        if let Some(slot) = self.slot.take() {
            slot.complete(result.as_ref().ok().map(Arc::clone));
        }
        result
    }
}

impl Drop for Activation<'_> {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.take() {
            slot.complete(None);
        }
    }
}

#[cfg(test)]
#[path = "async_slot_tests.rs"]
mod tests;
