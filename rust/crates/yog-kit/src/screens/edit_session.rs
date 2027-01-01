//! Lifecycle for a screen editing a target supplied by an asynchronous host.

use yog_sync::Arc;

/// Owns the target of an outstanding submission, without holding the
/// session lock while the caller performs I/O.
#[must_use = "complete or cancel the submission before reusing the session"]
pub struct EditSubmission<T, C> {
    token: Arc<()>,
    original: T,
    command: C,
}

impl<T, C> EditSubmission<T, C> {
    pub fn command(&self) -> &C {
        &self.command
    }
}

/// Coalesces deferred screen opens and guards the active editing target.
/// The caller provides synchronization and performs the actual screen and
/// transport operations outside the lock. A submission cannot be applied
/// to another session or restore a target that has since been replaced.
pub struct EditSession<T> {
    pending: Option<T>,
    active: Option<T>,
    in_flight: Option<Arc<()>>,
}

impl<T> Default for EditSession<T> {
    fn default() -> Self {
        Self {
            pending: None,
            active: None,
            in_flight: None,
        }
    }
}

impl<T> EditSession<T> {
    /// Queue the latest target. Returns true if an open needs scheduling;
    /// otherwise an already scheduled open will consume the replacement.
    pub fn request(&mut self, target: T) -> bool {
        self.end();
        self.pending.replace(target).is_none()
    }

    /// The deferred open consumes the latest target, without cloning it.
    pub fn begin(&mut self) -> Option<&T> {
        self.end();
        self.active = self.pending.take();
        self.active.as_ref()
    }

    /// Revoke the active target and any outstanding submission. A pending
    /// replacement survives the preceding screen's close callback.
    pub fn end(&mut self) {
        self.active = None;
        self.in_flight = None;
    }

    /// Validate and build a command before taking ownership of the target.
    /// Invalid input does not consume it; duplicate submits cannot take it.
    pub fn prepare<C>(
        &mut self,
        validate: impl FnOnce(&T) -> Option<C>,
    ) -> Option<EditSubmission<T, C>> {
        let command = validate(self.active.as_ref()?)?;
        let original = self.active.take()?;
        let token = Arc::new(());
        self.in_flight = Some(token.clone());
        Some(EditSubmission {
            token,
            original,
            command,
        })
    }

    /// Resolve the exact outstanding submission; true authorizes closing
    /// the current screen after a successful send. Failed sends restore
    /// only their own original target. Stale/foreign submissions are ignored.
    pub fn complete<C>(&mut self, submission: EditSubmission<T, C>, sent: bool) -> bool {
        if !self
            .in_flight
            .as_ref()
            .is_some_and(|token| Arc::ptr_eq(token, &submission.token))
        {
            return false;
        }
        self.in_flight = None;
        if !sent {
            self.active = Some(submission.original);
        }
        sent
    }
}

#[cfg(test)]
mod tests;
