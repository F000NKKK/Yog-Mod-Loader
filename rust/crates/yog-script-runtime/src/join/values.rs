use crate::{Task, TaskError, TaskOutcome};

use super::coordinator::Combination;

/// Copy-valued result storage is dense and unboxed. Initialize from the
/// first successful completion so no synthetic Default value is needed.
/// The coordinator reports each index once; no result is exposed before
/// every slot is replaced by its actual input value.
pub(super) struct AllValues<T> {
    remaining: usize,
    results: Option<Vec<T>>,
}

impl<T: Copy> AllValues<T> {
    pub(super) fn new(count: usize) -> Self {
        Self {
            remaining: count,
            results: None,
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
                let results = self.results.get_or_insert_with(|| {
                    let mut values = Vec::with_capacity(self.remaining);
                    // A Rust Copy type may implement Clone separately. Do
                    // not run user code while handling a completion.
                    values.resize_with(self.remaining, || **value);
                    values
                });
                results[index] = **value;
                self.remaining -= 1;
                (self.remaining == 0)
                    .then(|| Ok(self.results.take().expect("all result slots initialized")))
            }
        }
    }
}
