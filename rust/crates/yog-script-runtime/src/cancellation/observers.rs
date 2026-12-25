//! Reusable detachable cancellation observations for independently admitted
//! operations. Single-source tokens require no observer vector.
use std::{future::Future, pin::Pin, task::Context};

use crate::{Task, TaskFuture};

pub(crate) enum CancellationObservers {
    Single(TaskFuture<()>),
    Linked(Vec<TaskFuture<()>>),
}

impl CancellationObservers {
    pub(crate) fn new(signals: &[Task<()>]) -> Self {
        match signals {
            [signal] => Self::Single(signal.observe()),
            _ => Self::Linked(signals.iter().map(Task::observe).collect()),
        }
    }

    pub(crate) fn ready(&mut self, cx: &mut Context<'_>) -> bool {
        match self {
            Self::Single(observer) => Pin::new(observer).poll(cx).is_ready(),
            Self::Linked(observers) => observers
                .iter_mut()
                .any(|observer| Pin::new(observer).poll(cx).is_ready()),
        }
    }
}
