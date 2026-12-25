use super::coordinator::Combination;
use crate::{Task, TaskError, TaskOutcome};

pub(super) struct AllUnit {
    remaining: usize,
}

impl AllUnit {
    pub(super) fn new(remaining: usize) -> Self {
        Self { remaining }
    }
}

impl Combination<()> for AllUnit {
    type Output = ();

    fn completed(
        &mut self,
        _index: usize,
        _task: &Task<()>,
        outcome: &TaskOutcome<()>,
    ) -> Option<Result<Self::Output, TaskError>> {
        match outcome {
            Err(error) => Some(Err(error.clone())),
            Ok(_) => {
                self.remaining -= 1;
                (self.remaining == 0).then_some(Ok(()))
            }
        }
    }
}
