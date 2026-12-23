//! Lifetime owners and local resolution. The caller retains typed Arc handles.

use crate::graph::{Entry, Erased, Graph, Slot, release, slots};
use crate::{Arc, Error, Lifetime, ServiceKey};

/// The lifetime owner of scoped activations.
///
/// Dropping a scope releases its cached handles, in dependency order. A caller
/// which still owns an `Arc` retains ordinary Rust ownership; a scope is not a
/// way to invalidate or forcibly destroy an externally owned value.
pub struct Scope {
    graph: Arc<Graph>,
    scoped: Vec<Option<Slot>>,
}

impl Scope {
    pub(crate) fn new(graph: Arc<Graph>) -> Self {
        let scoped = slots(&graph.entries, Lifetime::Scoped);
        Self { graph, scoped }
    }

    /// Activates a service with its declared lifetime and returns a typed handle.
    /// Prefer importing this handle into a constructor once rather than
    /// looking it up repeatedly.
    ///
    /// # Errors
    /// The requested service is unregistered, or a factory failed.
    pub fn resolve<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Arc<T>, Error> {
        let key = ServiceKey::of::<T>();
        let index = self.graph.index(key)?;
        let entry = &self.graph.entries[index];
        let cached = match entry.lifetime {
            Lifetime::Singleton => self.graph.singletons[index].as_ref(),
            Lifetime::Scoped => self.scoped[index].as_ref(),
            Lifetime::Transient => None,
        };
        let erased = match cached {
            Some(slot) => self.cached(entry, slot)?,
            None => (entry.create)(self)?,
        };
        erased
            .downcast_ref::<Arc<T>>()
            .cloned()
            .ok_or(Error::TypeMismatch(key))
    }

    fn cached(&self, entry: &Entry, slot: &Slot) -> Result<Erased, Error> {
        // Only this service's slot is locked. The validated dependency DAG
        // prevents circular wait even across several concurrent activations.
        let mut stored = slot.lock();
        if let Some(service) = stored.as_ref() {
            return Ok(Arc::clone(service));
        }
        let service = (entry.create)(self)?;
        *stored = Some(Arc::clone(&service));
        Ok(service)
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        release(&mut self.scoped, &self.graph.order);
    }
}
