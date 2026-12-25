//! Terminal state publication and cancellation-safe observer registrations.
//! Wakers are notified after releasing the lock.

use std::{
    mem,
    task::{Context, Poll, Waker},
};

use crate::{TaskError, TaskOutcome, TaskStatus};
use yog_sync::{Arc, Mutex};

enum State<T> {
    Pending(Vec<Option<Waker>>),
    Complete(TaskOutcome<T>),
}

pub(crate) struct Shared<T> {
    state: Mutex<State<T>>,
}

impl<T> Shared<T> {
    pub(crate) fn pending() -> Self {
        Self {
            state: Mutex::new(State::Pending(Vec::new())),
        }
    }

    #[cfg(test)]
    pub(crate) fn observer_count(&self) -> usize {
        match &*self.state.lock() {
            State::Pending(waiters) => waiters.iter().flatten().count(),
            State::Complete(_) => 0,
        }
    }

    pub(crate) fn status(&self) -> TaskStatus {
        match &*self.state.lock() {
            State::Pending(_) => TaskStatus::Pending,
            State::Complete(outcome) => TaskStatus::outcome(outcome),
        }
    }

    pub(crate) fn result(&self) -> Option<TaskOutcome<T>> {
        match &*self.state.lock() {
            State::Pending(_) => None,
            State::Complete(outcome) => Some(outcome.clone()),
        }
    }

    /// The first terminal outcome wins. Never invoke a waker under the lock.
    pub(crate) fn complete(&self, outcome: TaskOutcome<T>) -> bool {
        self.complete_with(|| outcome)
    }

    /// A duplicate result never allocates a shared payload. Only the winning
    /// value is moved into an Arc, under the same terminal admission gate.
    pub(crate) fn complete_value(&self, value: T) -> bool {
        self.complete_with(|| Ok(Arc::new(value)))
    }

    pub(crate) fn complete_fault(&self, message: &str) -> bool {
        self.complete_with(|| Err(TaskError::fault(message)))
    }

    fn complete_with(&self, outcome: impl FnOnce() -> TaskOutcome<T>) -> bool {
        let waiters = {
            let mut state = self.state.lock();
            if matches!(&*state, State::Complete(_)) {
                return false;
            }
            match mem::replace(&mut *state, State::Complete(outcome())) {
                State::Pending(waiters) => waiters,
                State::Complete(_) => unreachable!("checked pending"),
            }
        };
        for waker in waiters.into_iter().flatten() {
            waker.wake();
        }
        true
    }

    pub(crate) fn poll(
        &self,
        registration: &mut Option<usize>,
        cx: &Context<'_>,
    ) -> Poll<TaskOutcome<T>> {
        let mut state = self.state.lock();
        match &mut *state {
            State::Complete(outcome) => {
                *registration = None;
                Poll::Ready(outcome.clone())
            }
            State::Pending(waiters) => {
                register(waiters, registration, cx.waker());
                Poll::Pending
            }
        }
    }

    pub(crate) fn unregister(&self, registration: &mut Option<usize>) {
        let Some(index) = registration.take() else {
            return;
        };
        let mut state = self.state.lock();
        if let State::Pending(waiters) = &mut *state {
            waiters[index] = None;
            while waiters.last().is_some_and(Option::is_none) {
                waiters.pop();
            }
        }
    }
}

fn register(waiters: &mut Vec<Option<Waker>>, registration: &mut Option<usize>, waker: &Waker) {
    if let Some(index) = *registration {
        if waiters[index]
            .as_ref()
            .is_none_or(|old| !old.will_wake(waker))
        {
            waiters[index] = Some(waker.clone());
        }
    } else if let Some(index) = waiters.iter().position(Option::is_none) {
        waiters[index] = Some(waker.clone());
        *registration = Some(index);
    } else {
        *registration = Some(waiters.len());
        waiters.push(Some(waker.clone()));
    }
}

#[cfg(test)]
mod tests;
