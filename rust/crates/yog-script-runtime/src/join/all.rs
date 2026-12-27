use crate::{Task, TaskError, TaskOutcome, publication::Publication};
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

// A failed combination can be the last owner of several completed results.
// Release each independently so a second destructor cannot abort unwinding.
impl<T> Drop for All<T> {
    fn drop(&mut self) {
        let mut publication = Publication::default();
        for result in self.results.drain(..).flatten() {
            publication.run(|| drop(result));
        }
        publication.finish();
    }
}
