use crate::{Task, TaskError, TaskOutcome};
use yog_sync::Arc;

use super::coordinator::Combination;

pub(super) struct All<T> {
    remaining: usize,
    results: Vec<Option<Arc<T>>>,
}

impl<T> All<T> {
    pub(super) fn new(count: usize) -> Self {
        Self {
            remaining: count,
            results: vec![None; count],
        }
    }
}

impl<T: Send + Sync + 'static> Combination<T> for All<T> {
    type Output = Vec<Arc<T>>;

    fn completed(
        &mut self,
        index: usize,
        _task: &Task<T>,
        outcome: &TaskOutcome<T>,
    ) -> Option<Result<Self::Output, TaskError>> {
        match outcome {
            Err(error) => Some(Err(error.clone())),
            Ok(value) => {
                self.results[index] = Some(value.clone());
                self.remaining -= 1;
                (self.remaining == 0).then(|| {
                    Ok(std::mem::take(&mut self.results)
                        .into_iter()
                        .map(|value| value.expect("every input completed successfully"))
                        .collect())
                })
            }
        }
    }
}
