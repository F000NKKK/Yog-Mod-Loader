//! Terminal state publication and cancellation-safe observer registrations.
//! Executor waker clone, drop and wake callbacks run outside the state lock.

use std::{
    mem,
    sync::atomic::{AtomicU8, Ordering},
    task::{Context, Poll, Waker},
};

use crate::{TaskError, TaskOutcome, TaskStatus, publication::Publication};
use yog_sync::{Arc, Mutex};

enum State<T> {
    Pending(Vec<Option<Waker>>),
    Joined(Box<JoinedWaiters>),
    Complete(TaskOutcome<T>),
}

struct JoinedWaiters {
    waiters: Vec<Option<Waker>>,
    owner: Arc<dyn Send + Sync>,
}

impl<T> State<T> {
    fn waiters(&mut self) -> Option<&mut Vec<Option<Waker>>> {
        match self {
            Self::Pending(waiters) => Some(waiters),
            Self::Joined(joined) => Some(&mut joined.waiters),
            Self::Complete(_) => None,
        }
    }
}

pub(crate) struct Shared<T> {
    state: Mutex<State<T>>,
    // Status has no payload or registration access. The terminal state is
    // published once, before the state lock is released and wakers are called.
    status: AtomicU8,
}

impl<T> Shared<T> {
    pub(crate) fn pending() -> Self {
        Self {
            state: Mutex::new(State::Pending(Vec::new())),
            status: AtomicU8::new(TaskStatus::Pending as u8),
        }
    }

    /// Retain the coordinator only while its combined result is pending.
    /// The coordinator holds a Weak back-reference to this output.
    pub(crate) fn retain_join(&self, owner: Arc<dyn Send + Sync>) {
        let mut state = self.state.lock();
        if let State::Pending(waiters) = &mut *state {
            *state = State::Joined(Box::new(JoinedWaiters {
                waiters: mem::take(waiters),
                owner,
            }));
        }
    }

    #[cfg(test)]
    pub(crate) fn observer_count(&self) -> usize {
        self.state
            .lock()
            .waiters()
            .map_or(0, |waiters| waiters.iter().flatten().count())
    }

    pub(crate) fn status(&self) -> TaskStatus {
        const PENDING: u8 = TaskStatus::Pending as u8;
        const SUCCEEDED: u8 = TaskStatus::Succeeded as u8;
        const FAULTED: u8 = TaskStatus::Faulted as u8;
        const CANCELLED: u8 = TaskStatus::Cancelled as u8;
        match self.status.load(Ordering::Acquire) {
            PENDING => TaskStatus::Pending,
            SUCCEEDED => TaskStatus::Succeeded,
            FAULTED => TaskStatus::Faulted,
            CANCELLED => TaskStatus::Cancelled,
            _ => unreachable!("only a valid task status is published"),
        }
    }

    pub(crate) fn result(&self) -> Option<TaskOutcome<T>> {
        // A pending observation may linearize at this acquire load. Do not
        // contend with the producer or waiter registry just to return None.
        if self.status() == TaskStatus::Pending {
            return None;
        }
        match &*self.state.lock() {
            State::Pending(_) | State::Joined(_) => None,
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
        // A published terminal outcome is permanent. In particular, dropping
        // an already completed source need not reacquire its registration lock.
        // Racing producers that still observe Pending use the admission gate.
        if self.status() != TaskStatus::Pending {
            return false;
        }
        let pending = {
            let mut state = self.state.lock();
            if matches!(&*state, State::Complete(_)) {
                return false;
            }
            let outcome = outcome();
            let status = TaskStatus::outcome(&outcome);
            let pending = mem::replace(&mut *state, State::Complete(outcome));
            self.status.store(status as u8, Ordering::Release);
            pending
        };
        let (waiters, owner) = match pending {
            State::Pending(waiters) => (waiters, None),
            State::Joined(joined) => {
                let JoinedWaiters { waiters, owner } = *joined;
                (waiters, Some(owner))
            }
            State::Complete(_) => unreachable!("checked pending"),
        };
        // A custom executor or joined coordinator must not strand observers
        // whose registrations have already been removed.
        let mut publication = Publication::default();
        if let Some(owner) = owner {
            publication.run(|| drop(owner));
        }
        for waker in waiters.into_iter().flatten() {
            publication.run(|| waker.wake());
        }
        publication.finish();
        true
    }

    pub(crate) fn poll(
        &self,
        registration: &mut Option<usize>,
        cx: &Context<'_>,
    ) -> Poll<TaskOutcome<T>> {
        self.poll_outcome(registration, cx, Clone::clone)
    }

    /// Borrowed observers project the terminal outcome while holding the
    /// same publication lock. The projection is internal, never user code.
    pub(crate) fn poll_outcome<R>(
        &self,
        registration: &mut Option<usize>,
        cx: &Context<'_>,
        project: impl Fn(&TaskOutcome<T>) -> R,
    ) -> Poll<R> {
        let mut prepared = None;
        loop {
            let mut state = self.state.lock();
            if let State::Complete(outcome) = &*state {
                *registration = None;
                let result = project(outcome);
                drop(state);
                return Poll::Ready(result);
            }
            let waiters = state.waiters().expect("checked pending");
            if let Some(index) = *registration
                && waiters[index]
                    .as_ref()
                    .is_some_and(|old| old.will_wake(cx.waker()))
            {
                drop(state);
                return Poll::Pending;
            }
            if let Some(waker) = prepared.take() {
                let retired = register(waiters, registration, waker);
                drop(state);
                drop(retired);
                return Poll::Pending;
            }
            drop(state);
            // RawWaker::clone may call back into this same task or allow a
            // concurrent completion. Recheck terminal state before admission.
            prepared = Some(cx.waker().clone());
        }
    }

    pub(crate) fn unregister(&self, registration: &mut Option<usize>) {
        let Some(index) = registration.take() else {
            return;
        };
        // The winner has already removed all registrations. No callback or
        // individual waiter cleanup remains for this observer.
        if self.status() != TaskStatus::Pending {
            return;
        }
        let retired = {
            let mut state = self.state.lock();
            state.waiters().and_then(|waiters| {
                let retired = waiters[index].take();
                while waiters.last().is_some_and(Option::is_none) {
                    waiters.pop();
                }
                retired
            })
        };
        drop(retired);
    }
}

fn register(
    waiters: &mut Vec<Option<Waker>>,
    registration: &mut Option<usize>,
    waker: Waker,
) -> Option<Waker> {
    if let Some(index) = *registration {
        waiters[index].replace(waker)
    } else if let Some(index) = waiters.iter().position(Option::is_none) {
        waiters[index] = Some(waker);
        *registration = Some(index);
        None
    } else {
        *registration = Some(waiters.len());
        waiters.push(Some(waker));
        None
    }
}

#[cfg(test)]
mod tests;
