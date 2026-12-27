//! Erased immutable activation registrations. A future borrows its factory
//! and its scope for the same lifetime; the graph outlives both references.

use std::{future::Future, marker::PhantomData};

use crate::{Arc, Dependencies, Error, ResolveFuture, Scope, ServiceKey, graph::Erased};

pub(crate) trait Factory: Send + Sync {
    fn supports_sync(&self) -> bool;

    fn create(&self, _: &Scope, key: ServiceKey) -> Result<Erased, Error> {
        Err(Error::AsyncActivationRequired(key))
    }

    fn create_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Erased>;
}

pub(crate) struct SyncRegistration<T: ?Sized, D, F> {
    dependencies: D,
    factory: F,
    marker: PhantomData<fn() -> Arc<T>>,
}

impl<T: ?Sized, D, F> SyncRegistration<T, D, F> {
    pub(crate) fn new(dependencies: D, factory: F) -> Self {
        Self {
            dependencies,
            factory,
            marker: PhantomData,
        }
    }
}

impl<T, D, F> Factory for SyncRegistration<T, D, F>
where
    T: ?Sized + Send + Sync + 'static,
    D: Dependencies,
    F: Fn(D::Values) -> Result<Arc<T>, Error> + Send + Sync + 'static,
{
    fn supports_sync(&self) -> bool {
        true
    }

    fn create(&self, scope: &Scope, _: ServiceKey) -> Result<Erased, Error> {
        let service = (self.factory)(self.dependencies.resolve(scope)?)?;
        Ok(Arc::new(service))
    }

    fn create_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Erased> {
        Box::pin(async move {
            let service = (self.factory)(self.dependencies.resolve_inline(scope).await?)?;
            Ok(Arc::new(service) as Erased)
        })
    }
}

pub(crate) struct AsyncRegistration<T: ?Sized, D, F> {
    dependencies: D,
    factory: F,
    marker: PhantomData<fn() -> Arc<T>>,
}

impl<T: ?Sized, D, F> AsyncRegistration<T, D, F> {
    pub(crate) fn new(dependencies: D, factory: F) -> Self {
        Self {
            dependencies,
            factory,
            marker: PhantomData,
        }
    }
}

impl<T, D, F, Fut> Factory for AsyncRegistration<T, D, F>
where
    T: ?Sized + Send + Sync + 'static,
    D: Dependencies,
    F: Fn(D::Values) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Arc<T>, Error>> + Send + 'static,
{
    fn supports_sync(&self) -> bool {
        false
    }

    fn create_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Erased> {
        Box::pin(async move {
            let service = (self.factory)(self.dependencies.resolve_inline(scope).await?).await?;
            Ok(Arc::new(service) as Erased)
        })
    }
}
