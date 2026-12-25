//! A validated composition root and its shared singleton graph.

use crate::graph::Graph;
use crate::{Arc, Error, Scope, ServiceKey};

/// A validated composition graph and its singleton owner.
///
/// Cloning the container shares exactly this root, never a global registry.
#[derive(Clone)]
pub struct Container {
    graph: Arc<Graph>,
}

impl Container {
    pub(crate) fn new(graph: Graph) -> Self {
        Self {
            graph: Arc::new(graph),
        }
    }

    /// Tests membership of the immutable registration graph. This is not
    /// activation or a liveness check; the metadata remains available after
    /// disposal, and registrations requiring async activation count as present.
    #[must_use]
    pub fn is_registered<T: ?Sized + 'static>(&self) -> bool {
        self.graph.contains(ServiceKey::of::<T>())
    }

    /// Tests an exact qualified registration, without default fallback.
    #[must_use]
    pub fn is_registered_keyed<T: ?Sized + 'static, K: ?Sized + 'static>(&self) -> bool {
        self.graph.contains(ServiceKey::keyed::<T, K>())
    }

    /// Starts an independent scope, sharing only this container's singletons.
    ///
    /// # Panics
    /// The caller explicitly disposed the root. Use `try_scope` to check.
    #[must_use]
    pub fn scope(&self) -> Scope {
        self.try_scope()
            .expect("cannot create a scope from a disposed container")
    }

    /// Starts a scope only while the root is open.
    ///
    /// # Errors
    /// The root has begun disposal.
    pub fn try_scope(&self) -> Result<Scope, Error> {
        if self.graph.closed {
            return Err(Error::ContainerDisposed);
        }
        Ok(Scope::new(Arc::clone(&self.graph)))
    }

    /// Dispose singleton activations after every scope and cloned root has
    /// been released. A cancelled wait can be resumed on this root.
    ///
    /// # Errors
    /// Other lifetime owners remain, or one or more disposal callbacks failed.
    pub async fn dispose_async(&mut self) -> Result<(), Error> {
        let graph = Arc::get_mut(&mut self.graph).ok_or(Error::ContainerInUse)?;
        graph.dispose_async().await
    }
}
