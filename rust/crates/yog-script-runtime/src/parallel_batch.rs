//! CPU batches transfer owned, independent work to the existing scheduler.
//! The barrier publishes results in input order, not completion order.
use crate::{TaskError, scheduler::panic_text};
use std::{
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind},
};
use tokio::{runtime::Handle, task::JoinSet};
use yog_sync::Arc;

pub(crate) async fn map_owned<T, R, F>(
    handle: &Handle,
    workers: NonZeroUsize,
    input: Vec<T>,
    operation: F,
) -> Result<Vec<R>, TaskError>
where
    T: Send + 'static,
    R: Send + 'static,
    F: Fn(T) -> Result<R, TaskError> + Send + Sync + 'static,
{
    let count = input.len();
    let groups = count.min(workers.get());
    if groups <= 1 {
        return run_group(input, &operation);
    }
    let chunk = count.div_ceil(groups);
    let operation = Arc::new(operation);
    let mut input = input.into_iter();
    let mut jobs = JoinSet::new();
    let mut ordered = Vec::new();
    loop {
        let group: Vec<_> = input.by_ref().take(chunk).collect();
        if group.is_empty() {
            break;
        }
        let index = ordered.len();
        ordered.push(None);
        let operation = Arc::clone(&operation);
        jobs.spawn_on(
            async move { (index, run_group(group, &*operation)) },
            handle,
        );
    }
    while let Some(joined) = jobs.join_next().await {
        let (index, result) = joined.map_err(|error| {
            if error.is_cancelled() {
                TaskError::Cancelled
            } else {
                TaskError::Fault(panic_text(&*error.into_panic()))
            }
        })?;
        ordered[index] = Some(result?);
    }
    let mut results = Vec::with_capacity(count);
    for group in ordered {
        results.extend(group.expect("every group joined"));
    }
    Ok(results)
}

fn run_group<T, R>(
    input: Vec<T>,
    operation: &impl Fn(T) -> Result<R, TaskError>,
) -> Result<Vec<R>, TaskError> {
    match catch_unwind(AssertUnwindSafe(|| {
        input.into_iter().map(operation).collect()
    })) {
        Ok(result) => result,
        Err(panic) => Err(TaskError::Fault(panic_text(&*panic))),
    }
}
