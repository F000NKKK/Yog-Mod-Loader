use crate::{Task, TaskError, TaskOutcome};

use super::coordinator::Combination;

/// Scalar result storage is dense and unboxed. The coordinator calls each
/// index at most once; no value is exposed before every index is written.
pub(super) struct AllValues<T> {
    remaining: usize,
    results: Vec<T>,
}

impl<T: Copy + Default> AllValues<T> {
    pub(super) fn new(count: usize) -> Self {
        Self {
            remaining: count,
            results: vec![T::default(); count],
        }
    }
}

impl<T: Copy + Send + Sync + 'static> Combination<T> for AllValues<T> {
    type Output = Vec<T>;

    fn completed(
        &mut self,
        index: usize,
        _task: &Task<T>,
        outcome: &TaskOutcome<T>,
    ) -> Option<Result<Self::Output, TaskError>> {
        match outcome {
            Err(error) => Some(Err(error.clone())),
            Ok(value) => {
                self.results[index] = **value;
                self.remaining -= 1;
                (self.remaining == 0).then(|| Ok(std::mem::take(&mut self.results)))
            }
        }
    }
}
