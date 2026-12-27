//! Lifetime owners and local resolution. The caller retains typed Arc handles.

use crate::async_slot::Claim;
use crate::disposal::Disposal;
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
    scoped: Vec<Slot>,
    closed: bool,
    disposal: Mutex<Option<Box<Disposal>>>,
}

impl Scope {
    pub(crate) fn new(graph: Arc<Graph>) -> Self {
        let scoped = slots(&graph.requires_async, &graph.scoped_order);
        Self {
            graph,
            scoped,
            closed: false,
            disposal: Mutex::new(None),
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

    /// Activates a service with its declared lifetime and returns a typed handle.
    /// Prefer importing this handle into a constructor once rather than
    /// looking it up repeatedly.
    ///
    /// # Errors
    /// The service is unregistered, a factory failed, or asynchronous activation
    /// is required for the service or one of its dependencies.
    pub fn resolve<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Arc<T>, Error> {
        self.resolve_at(ServiceKey::of::<T>())
    }

    /// Resolves an exact service and type qualifier, with no default fallback.
    /// # Errors
    /// Missing service, failed factory, or asynchronous activation required.
    pub fn resolve_keyed<T: ?Sized + Send + Sync + 'static, K: ?Sized + 'static>(
        &self,
    ) -> Result<Arc<T>, Error> {
        self.resolve_at(ServiceKey::keyed::<T, K>())
    }

    /// Optional activation: only an absent registration returns `None`.
    /// A disposed scope, async-only activation or factory error propagates.
    /// # Errors
    /// The scope is disposed or the registered service cannot be activated.
    pub fn try_resolve<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Option<Arc<T>>, Error> {
        self.try_resolve_at(ServiceKey::of::<T>())
    }

    /// Optional activation of the exact qualified service, without fallback.
    /// # Errors
    /// The scope is disposed or the registered service cannot be activated.
    pub fn try_resolve_keyed<T: ?Sized + Send + Sync + 'static, K: ?Sized + 'static>(
        &self,
    ) -> Result<Option<Arc<T>>, Error> {
        self.try_resolve_at(ServiceKey::keyed::<T, K>())
    }

    fn try_resolve_at<T: ?Sized + Send + Sync + 'static>(
        &self,
        key: ServiceKey,
    ) -> Result<Option<Arc<T>>, Error> {
        if self.closed {
            return Err(Error::ScopeDisposed);
        }
        self.graph
            .find_index(key)
            .map(|index| self.resolve_sync_index(key, index))
            .transpose()
    }

    fn resolve_at<T: ?Sized + Send + Sync + 'static>(
        &self,
        key: ServiceKey,
    ) -> Result<Arc<T>, Error> {
        if self.closed {
            return Err(Error::ScopeDisposed);
        }
        let index = self.graph.index(key)?;
        self.resolve_sync_index(key, index)
    }

    fn resolve_sync_index<T: ?Sized + Send + Sync + 'static>(
        &self,
        key: ServiceKey,
        index: usize,
    ) -> Result<Arc<T>, Error> {
        if self.graph.requires_async[index] {
            return Err(Error::AsyncActivationRequired(key));
        }
        let entry = &self.graph.entries[index];
        match self.slot(entry) {
            Some(Slot::Sync(slot)) => self.cached(entry, slot),
            None => Self::typed(&self.create(entry)?, key),
            Some(Slot::Async(_)) => Err(Error::AsyncActivationRequired(key)),
        }
    }

    /// Activates a service without holding a lifetime-cache lock across await.
    /// Sync-only graphs still execute their explicitly synchronous factories
    /// on the caller; use asynchronous registrations for suspending work.
    ///
    /// # Errors
    /// The service is unregistered or a factory failed.
    pub async fn resolve_async<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Arc<T>, Error> {
        self.resolve_async_at(ServiceKey::of::<T>()).await
    }

    /// Resolves an exact qualified service using the same async cache.
    /// # Errors
    /// Missing service or failed activation.
    pub async fn resolve_keyed_async<T: ?Sized + Send + Sync + 'static, K: ?Sized + 'static>(
        &self,
    ) -> Result<Arc<T>, Error> {
        self.resolve_async_at(ServiceKey::keyed::<T, K>()).await
    }

    /// Optional async activation, sharing the regular lifetime slots.
    /// # Errors
    /// The scope is disposed or the registered activation fails.
    pub async fn try_resolve_async<T: ?Sized + Send + Sync + 'static>(
        &self,
    ) -> Result<Option<Arc<T>>, Error> {
        self.try_resolve_async_at(ServiceKey::of::<T>()).await
    }

    /// Optional async activation of the exact qualified service.
    /// # Errors
    /// The scope is disposed or the registered activation fails.
    pub async fn try_resolve_keyed_async<T: ?Sized + Send + Sync + 'static, K: ?Sized + 'static>(
        &self,
    ) -> Result<Option<Arc<T>>, Error> {
        self.try_resolve_async_at(ServiceKey::keyed::<T, K>()).await
    }

    async fn try_resolve_async_at<T: ?Sized + Send + Sync + 'static>(
        &self,
        key: ServiceKey,
    ) -> Result<Option<Arc<T>>, Error> {
        if self.closed {
            return Err(Error::ScopeDisposed);
        }
        let Some(index) = self.graph.find_index(key) else {
            return Ok(None);
        };
        self.resolve_async_index(key, index).await.map(Some)
    }

    async fn resolve_async_at<T: ?Sized + Send + Sync + 'static>(
        &self,
        key: ServiceKey,
    ) -> Result<Arc<T>, Error> {
        if self.closed {
            return Err(Error::ScopeDisposed);
        }
        let index = self.graph.index(key)?;
        self.resolve_async_index(key, index).await
    }

    async fn resolve_async_index<T: ?Sized + Send + Sync + 'static>(
        &self,
        key: ServiceKey,
        index: usize,
    ) -> Result<Arc<T>, Error> {
        if !self.graph.requires_async[index] {
            return self.resolve_sync_index(key, index);
        }
        let entry = &self.graph.entries[index];
        let erased = match self.slot(entry) {
            Some(Slot::Async(slot)) => match slot.claim::<T>().await {
                Claim::Cached(value) => return value.ok_or(Error::TypeMismatch(key)),
                Claim::Activate(activation) => {
                    let result = (entry.create_async)(self).await;
                    activation.publish(result)?
                }
            },
            None => (entry.create_async)(self).await?,
            Some(Slot::Sync(_)) => return Err(Error::TypeMismatch(key)),
        };
        Self::typed(&erased, key)
    }

    /// Close this scope and await explicit disposal of its activated scoped
    /// services, consumers before dependencies. No lifetime lock is held
    /// across await. Cancelling this wait preserves progress for another call.
    ///
    /// # Errors
    /// Returns every reported disposer failure after all callbacks finish.
    pub async fn dispose_async(&mut self) -> Result<(), Error> {
        self.closed = true;
        let disposal = self
            .disposal
            .get_mut()
            .get_or_insert_with(|| Box::new(Disposal::new(self.scoped.len())));
        disposal
            .drain(
                &mut self.scoped,
                &self.graph.entries,
                &self.graph.scoped_order,
            )
            .await
    }

    fn slot(&self, entry: &Entry) -> Option<&Slot> {
        match entry.lifetime {
            Lifetime::Singleton => Some(&self.graph.singletons[entry.cache_index]),
            Lifetime::Scoped => Some(&self.scoped[entry.cache_index]),
            Lifetime::Transient => None,
        }
    }

    fn typed<T: ?Sized + Send + Sync + 'static>(
        erased: &Erased,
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

    fn cached<T: ?Sized + Send + Sync + 'static>(
        &self,
        entry: &Entry,
        slot: &Mutex<Option<Erased>>,
    ) -> Result<Arc<T>, Error> {
        // Only this service's synchronous slot is locked. The validated
        // dependency DAG prevents circular wait even across activations.
        // Clone the requested typed handle directly from the cached value.
        let mut stored = slot.lock();
        if let Some(service) = stored.as_ref() {
            return Self::typed(service, entry.key);
        }
        let service = self.create(entry)?;
        let result = Self::typed(&service, entry.key);
        *stored = Some(service);
        result
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        release(self.disposal.get_mut().take(), &mut self.scoped);
    }
}
