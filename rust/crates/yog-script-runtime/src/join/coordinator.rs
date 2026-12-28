use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, Wake, Waker},
};

use crate::{Task, TaskError, TaskFuture, TaskOutcome, publication::Publication, shared::Shared};
use yog_sync::{Arc, Mutex, Weak};

pub(super) trait Combination<T>: Send + 'static {
    type Output: Send + Sync + 'static;

    fn completed(
        &mut self,
        index: usize,
        task: &Task<T>,
        outcome: &TaskOutcome<T>,
    ) -> Option<Result<Self::Output, TaskError>>;
}

struct Entry<T> {
    task: Task<T>,
    observer: TaskFuture<T>,
}

struct Observations<T, P> {
    entries: Vec<Option<Entry<T>>>,
    policy: P,
}

pub(super) struct Coordinator<T, P: Combination<T>> {
    output: Weak<Shared<P::Output>>,
    observations: Mutex<Option<Observations<T, P>>>,
}

impl<T: Send + Sync + 'static, P: Combination<T>> Coordinator<T, P> {
    pub(super) fn start(tasks: &[Task<T>], mut policy: P) -> Task<P::Output> {
        // Process only the terminal prefix. Once a pending input is found,
        // register it before inspecting later inputs (first-completion order).
        let mut start = 0;
        for (index, task) in tasks.iter().enumerate() {
            let Some(outcome) = task.result() else { break };
            if let Some(result) = policy.completed(index, task, &outcome) {
                return match result {
                    Ok(value) => Task::from_result(value),
                    Err(error) => Task::from_error(error),
                };
            }
            start = index + 1;
        }
        Self::subscribe(tasks, policy, start)
    }

    pub(super) fn subscribe(tasks: &[Task<T>], policy: P, start: usize) -> Task<P::Output> {
        let shared = Arc::new(Shared::pending());
        if tasks.is_empty() {
            return Task::pending(shared);
        }
        let mut guarded = false;
        let coordinator = Arc::new(Self {
            output: Arc::downgrade(&shared),
            observations: Mutex::new(Some(Observations {
                entries: tasks
                    .iter()
                    .enumerate()
                    .map(|(index, task)| {
                        (index >= start).then(|| {
                            guarded |= task.wait_guard_identity().is_some();
                            Entry {
                                task: task.clone(),
                                observer: task.observe_terminal(),
                            }
                        })
                    })
                    .collect(),
                policy,
            })),
        });
        shared.retain_join(coordinator.clone());
        for index in start..tasks.len() {
            if coordinator.observe(index) {
                break;
            }
        }
        let output = Task::pending(shared);
        if let [task] = tasks {
            task.forward_wait_guard(output)
        } else if guarded {
            coordinator.forward_sole_dependency_guards(output)
        } else {
            output
        }
    }

    /// Once the initial terminal prefix and successful companions have been
    /// observed, repeated handles to the remaining actual completion are
    /// still a single dependency. A join with an independent pending input
    /// might instead fail or race to a different winner; do not guard it.
    fn forward_sole_dependency_guards(&self, output: Task<P::Output>) -> Task<P::Output> {
        let guards = {
            let observations = self.observations.lock();
            let Some(state) = observations.as_ref() else {
                return output;
            };
            let mut pending = state.entries.iter().flatten();
            let Some(first) = pending.next() else {
                return output;
            };
            let identity = first.task.pending_identity();
            if identity.is_none() || pending.any(|entry| entry.task.pending_identity() != identity)
            {
                return output;
            }
            let mut seen = std::collections::HashSet::new();
            state
                .entries
                .iter()
                .flatten()
                .filter(|entry| {
                    entry
                        .task
                        .wait_guard_identity()
                        .is_some_and(|id| seen.insert(id))
                })
                .map(|entry| entry.task.clone())
                .collect::<Vec<_>>()
        };
        // Refusal closures and task owners are never dropped or invoked
        // under the coordinator's observation lock.
        guards
            .into_iter()
            .fold(output, |output, task| task.forward_wait_guard(output))
    }

    /// Returns true once the result has been selected. A per-input waker
    /// reports only its own completion, so a later input cannot replace an
    /// already observed winner and an all-combination is linear in input size.
    fn observe(self: &Arc<Self>, index: usize) -> bool {
        let (entry, outcome, remaining, selected) = {
            let mut guard = self.observations.lock();
            let Some(state) = guard.as_mut() else {
                return true;
            };
            let Some(entry) = state.entries[index].as_mut() else {
                return false;
            };
            let Some(outcome) = self.poll_entry(index, entry) else {
                return false;
            };
            let selected = state.policy.completed(index, &entry.task, &outcome);
            let entry = state.entries[index].take();
            let remaining = if selected.is_some() {
                guard.take()
            } else {
                None
            };
            (entry, outcome, remaining, selected)
        };
        // Input results may own user objects. Never drop those objects or
        // notify downstream observers while holding the coordinator lock.
        let mut publication = Publication::default();
        publication.run(|| drop(entry));
        publication.run(|| drop(outcome));
        if let Some(remaining) = remaining {
            // Retire each independent owner even if one user destructor panics.
            for entry in remaining.entries {
                publication.run(|| drop(entry));
            }
            publication.run(|| drop(remaining.policy));
        }
        let terminal = selected.is_some();
        if let Some(result) = selected {
            publication.run(|| {
                if let Some(output) = self.output.upgrade() {
                    match result {
                        Ok(value) => {
                            output.complete_value(value);
                        }
                        Err(error) => {
                            output.complete(Err(error));
                        }
                    }
                }
            });
        }
        publication.finish();
        terminal
    }

    fn poll_entry(self: &Arc<Self>, index: usize, entry: &mut Entry<T>) -> Option<TaskOutcome<T>> {
        if let Some(outcome) = entry.task.result() {
            return Some(outcome);
        }
        let waker = Waker::from(Arc::new(InputWake {
            coordinator: Arc::downgrade(self),
            index,
        }));
        match Pin::new(&mut entry.observer).poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(outcome) => Some(outcome),
            Poll::Pending => None,
        }
    }
}

struct InputWake<T, P: Combination<T>> {
    coordinator: Weak<Coordinator<T, P>>,
    index: usize,
}

impl<T: Send + Sync + 'static, P: Combination<T>> Wake for InputWake<T, P> {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if let Some(coordinator) = self.coordinator.upgrade() {
            coordinator.observe(self.index);
        }
    }
}
