//! Lifetime owners and local resolution. The caller retains typed Arc handles.

use crate::async_slot::Claim;
use crate::graph::{Entry, Erased, Graph, Slot, release, slots};
use crate::{Arc, Error, Lifetime, ServiceKey};
use yog_sync::Mutex;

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
        let scoped = slots(&graph.entries, &graph.requires_async, Lifetime::Scoped);
        Self { graph, scoped }
    }

    /// Activates a service with its declared lifetime and returns a typed handle.
    /// Prefer importing this handle into a constructor once rather than
    /// looking it up repeatedly.
    ///
    /// # Errors
    /// The service is unregistered, a factory failed, or asynchronous activation
    /// is required for the service or one of its dependencies.
    pub fn resolve<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Arc<T>, Error> {
        let key = ServiceKey::of::<T>();
        let index = self.graph.index(key)?;
        if self.graph.requires_async[index] {
            return Err(Error::AsyncActivationRequired(key));
        }
        let entry = &self.graph.entries[index];
        let erased = match self.slot(index, entry.lifetime) {
            Some(Slot::Sync(slot)) => self.cached(entry, slot)?,
            None => self.create(entry)?,
            Some(Slot::Async(_)) => return Err(Error::AsyncActivationRequired(key)),
        };
        Self::typed(erased, key)
    }

    /// Activates a service without holding a lifetime-cache lock across await.
    /// Sync-only graphs still execute their explicitly synchronous factories
    /// on the caller; use asynchronous registrations for suspending work.
    ///
    /// # Errors
    /// The service is unregistered or a factory failed.
    pub async fn resolve_async<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Arc<T>, Error> {
        let key = ServiceKey::of::<T>();
        let index = self.graph.index(key)?;
        if !self.graph.requires_async[index] {
            return self.resolve();
        }
        let entry = &self.graph.entries[index];
        let erased = match self.slot(index, entry.lifetime) {
            Some(Slot::Async(slot)) => match slot.claim().await {
                Claim::Cached(value) => value,
                Claim::Activate(activation) => {
                    let result = (entry.create_async)(self).await;
                    activation.publish(result)?
                }
            },
            None => (entry.create_async)(self).await?,
            Some(Slot::Sync(_)) => return Err(Error::TypeMismatch(key)),
        };
        Self::typed(erased, key)
    }

    fn slot(&self, index: usize, lifetime: Lifetime) -> Option<&Slot> {
        match lifetime {
            Lifetime::Singleton => self.graph.singletons[index].as_ref(),
            Lifetime::Scoped => self.scoped[index].as_ref(),
            Lifetime::Transient => None,
        }
    }

    fn typed<T: ?Sized + Send + Sync + 'static>(
        erased: Erased,
        key: ServiceKey,
    ) -> Result<Arc<T>, Error> {
        erased
            .downcast_ref::<Arc<T>>()
            .cloned()
            .ok_or(Error::TypeMismatch(key))
    }

    fn create(&self, entry: &Entry) -> Result<Erased, Error> {
        entry
            .create
            .as_ref()
            .ok_or(Error::AsyncActivationRequired(entry.key))?(self)
    }

    fn cached(&self, entry: &Entry, slot: &Mutex<Option<Erased>>) -> Result<Erased, Error> {
        // Only this service's synchronous slot is locked. The validated
        // dependency DAG prevents circular wait even across activations.
        let mut stored = slot.lock();
        if let Some(service) = stored.as_ref() {
            return Ok(Arc::clone(service));
        }
        let service = self.create(entry)?;
        *stored = Some(Arc::clone(&service));
        Ok(service)
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        release(&mut self.scoped, &self.graph.order);
    }
}
