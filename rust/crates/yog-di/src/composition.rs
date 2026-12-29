//! Own the application scope and its container as one composition lifetime.

use crate::{Container, ContainerBuilder, Error, Scope};

/// An isolated composition root with one application-lifetime scope.
///
/// The consumer borrows its scope to resolve services, while the host retains
/// ownership of both lifetimes. No global service locator or cloned container
/// is required. Explicit shutdown drains scoped services before singletons,
/// including when a disposer fails or an awaiting host cancels and retries.
pub struct CompositionRoot {
    scope: Option<Scope>,
    container: Container,
    closing: bool,
    scope_failure: Option<Error>,
}

impl CompositionRoot {
    /// Validate the complete graph before creating the application scope.
    ///
    /// # Errors
    /// Invalid or incomplete dependency graph.
    pub fn build(builder: ContainerBuilder) -> Result<Self, Error> {
        let container = builder.build()?;
        let scope = container.scope();
        Ok(Self {
            scope: Some(scope),
            container,
            closing: false,
            scope_failure: None,
        })
    }

    /// Borrow the application scope without transferring ownership.
    ///
    /// # Errors
    /// Shutdown has started.
    pub fn scope(&self) -> Result<&Scope, Error> {
        if self.closing {
            return Err(Error::ScopeDisposed);
        }
        self.scope.as_ref().ok_or(Error::ScopeDisposed)
    }

    /// Close scoped services first, then release singleton services.
    ///
    /// The owner remains valid when the wait is cancelled; another call
    /// resumes the outstanding disposal. A completed call is idempotent.
    ///
    /// # Errors
    /// All disposer failures across both lifetimes, in shutdown order.
    pub async fn dispose_async(&mut self) -> Result<(), Error> {
        self.closing = true;
        if let Some(scope) = &mut self.scope {
            self.scope_failure = scope.dispose_async().await.err();
            self.scope.take();
        }
        let root_failure = self.container.dispose_async().await.err();
        match (&self.scope_failure, root_failure) {
            (None, None) => Ok(()),
            (Some(failure), None) => Err(failure.clone()),
            (None, Some(failure)) => Err(failure),
            (Some(Error::DisposalFailed(scoped)), Some(Error::DisposalFailed(mut root))) => {
                let mut failures = scoped.clone();
                failures.append(&mut root);
                Err(Error::DisposalFailed(failures))
            }
            // Scope disposal only returns DisposalFailed. Container is private,
            // so no additional graph owners may prevent root shutdown.
            (_, Some(failure)) => Err(failure),
        }
    }
}

#[cfg(test)]
mod tests;
