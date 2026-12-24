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
}

/// A signalled waiter keeps its reservation until it polls or drops.
enum WaiterSlot {
    Vacant,
    Registered(Option<Waker>),
}

impl WaiterSlot {
    fn take_waker(&mut self) -> Option<Waker> {
        match self {
            Self::Vacant => None,
            Self::Registered(waker) => waker.take(),
        }
    }

    fn is_vacant(&self) -> bool {
        matches!(self, Self::Vacant)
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

impl Waiting<'_> {
    fn unregister(&mut self, state: &mut State) {
        if let Some(index) = self.index.take() {
            state.waiters[index] = WaiterSlot::Vacant;
            while state.waiters.last().is_some_and(WaiterSlot::is_vacant) {
                state.waiters.pop();
            }
        }
    }

    fn register(&mut self, state: &mut State, waker: &Waker) {
        if let Some(index) = self.index {
            if let WaiterSlot::Registered(previous) = &mut state.waiters[index]
                && previous.as_ref().is_none_or(|old| !old.will_wake(waker))
            {
                *previous = Some(waker.clone());
            }
        } else if let Some(index) = state.waiters.iter().position(WaiterSlot::is_vacant) {
            state.waiters[index] = WaiterSlot::Registered(Some(waker.clone()));
            self.index = Some(index);
        } else {
            self.index = Some(state.waiters.len());
            state
                .waiters
                .push(WaiterSlot::Registered(Some(waker.clone())));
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
