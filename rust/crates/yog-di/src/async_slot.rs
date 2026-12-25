//! A cancellation-safe asynchronous lifetime slot. A reservation owns the
//! activation, never the state lock; waiting callers are woken on completion,
//! failure, panic or cancellation of the activating future.

use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

use yog_sync::Mutex;

use crate::{Arc, Error, graph::Erased};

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

pub(crate) enum Claim<'a> {
    Cached(Erased),
    Activate(Activation<'a>),
}

impl AsyncSlot {
    pub(crate) fn claim(&self) -> impl Future<Output = Claim<'_>> + Send + '_ {
        Waiting {
            slot: self,
            index: None,
        }
    }

    pub(crate) fn take(&mut self) -> Option<Erased> {
        self.state.get_mut().value.take()
    }

    fn complete(&self, value: Option<Erased>) {
        let wakers = {
            let mut state = self.state.lock();
            state.value = value;
            state.activating = false;
            state
                .waiters
                .iter_mut()
                .filter_map(WaiterSlot::take_waker)
                .collect::<Vec<_>>()
        };
        // Wake outside the lock: a custom executor may poll immediately.
        for waker in wakers {
            waker.wake();
        }
    }
}

struct Waiting<'a> {
    slot: &'a AsyncSlot,
    index: Option<usize>,
}

impl State {
    fn insert_waiter(&mut self, waker: &Waker) -> usize {
        let registered = WaiterSlot::Registered(Some(waker.clone()));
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

    fn remove_waiter(&mut self, index: usize) {
        self.waiters[index] = WaiterSlot::Vacant(self.vacant);
        self.vacant = Some(index);
        self.registered -= 1;
        if self.registered == 0 {
            self.waiters.clear();
            self.vacant = None;
        }
    }
}

impl Waiting<'_> {
    fn unregister(&mut self, state: &mut State) {
        if let Some(index) = self.index.take() {
            state.remove_waiter(index);
        }
    }

    fn register(&mut self, state: &mut State, waker: &Waker) {
        if let Some(index) = self.index {
            if let WaiterSlot::Registered(previous) = &mut state.waiters[index]
                && previous.as_ref().is_none_or(|old| !old.will_wake(waker))
            {
                *previous = Some(waker.clone());
            }
        } else {
            self.index = Some(state.insert_waiter(waker));
        }
    }
}

impl<'a> Future for Waiting<'a> {
    type Output = Claim<'a>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let slot = self.slot;
        let mut state = slot.state.lock();
        if let Some(value) = state.value.as_ref().map(Arc::clone) {
            self.unregister(&mut state);
            return Poll::Ready(Claim::Cached(value));
        }
        if !state.activating {
            state.activating = true;
            self.unregister(&mut state);
            return Poll::Ready(Claim::Activate(Activation { slot: Some(slot) }));
        }
        self.register(&mut state, cx.waker());
        Poll::Pending
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if self.index.is_some() {
            let slot = self.slot;
            self.unregister(&mut slot.state.lock());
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
