use super::coordinator::Combination;
use crate::{Task, TaskError, TaskOutcome};

pub(super) struct Any;

impl<T: Send + Sync + 'static> Combination<T> for Any {
    type Output = Task<T>;

    fn completed(
        &mut self,
        _index: usize,
        task: &Task<T>,
        _outcome: &TaskOutcome<T>,
    ) -> Option<Result<Self::Output, TaskError>> {
        Some(Ok(task.clone()))
    }
}
