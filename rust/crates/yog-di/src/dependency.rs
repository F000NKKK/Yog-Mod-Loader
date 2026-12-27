//! Closed, composable type declarations for a factory's inputs.

use std::{future::Future, marker::PhantomData, pin::Pin};

use crate::{Arc, Error, Scope, ServiceKey};

/// A cancellable asynchronous dependency resolution. No slot lock is held
/// across its suspension points.
pub type ResolveFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

mod sealed {
    pub trait Sealed {}
}

/// The declared inputs of a factory, represented by unit, a dependency or
/// a nested pair of dependency sets. Factories receive these typed handles,
/// never a container or service locator.
pub trait Dependencies: sealed::Sealed + Send + Sync + 'static {
    /// The types passed to the factory.
    type Values: Send;

    #[doc(hidden)]
    fn keys(&self, keys: &mut Vec<ServiceKey>);

    #[doc(hidden)]
    fn resolve(&self, scope: &Scope) -> Result<Self::Values, Error>;

    #[doc(hidden)]
    fn resolve_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Self::Values>;

    /// Closed dependency sets can keep their concrete future in the factory
    /// frame; only the outer erased activation needs a boxed future.
    #[doc(hidden)]
    fn resolve_inline<'a>(
        &'a self,
        scope: &'a Scope,
    ) -> impl Future<Output = Result<Self::Values, Error>> + Send + 'a
    where
        Self: Sized;
}

/// A dependency on the service type `T`.
pub struct Dependency<T: ?Sized>(PhantomData<fn() -> T>);

/// Declares a typed service input to a registration.
#[must_use]
pub fn dependency<T: ?Sized + Send + Sync + 'static>() -> Dependency<T> {
    Dependency(PhantomData)
}

/// A zero-sized declaration of a qualified service dependency.
pub struct KeyedDependency<T: ?Sized, K: ?Sized>(PhantomData<fn() -> T>, PhantomData<fn() -> K>);

/// Declares an input with an exact type qualifier.
#[must_use]
pub fn keyed_dependency<T: ?Sized + Send + Sync + 'static, K: ?Sized + 'static>()
-> KeyedDependency<T, K> {
    KeyedDependency(PhantomData, PhantomData)
}

impl<T: ?Sized, K: ?Sized> sealed::Sealed for KeyedDependency<T, K> {}

impl<T: ?Sized + Send + Sync + 'static, K: ?Sized + 'static> Dependencies
    for KeyedDependency<T, K>
{
    type Values = Arc<T>;

    fn keys(&self, keys: &mut Vec<ServiceKey>) {
        keys.push(ServiceKey::keyed::<T, K>());
    }

    fn resolve(&self, scope: &Scope) -> Result<Self::Values, Error> {
        scope.resolve_keyed::<T, K>()
    }

    fn resolve_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Self::Values> {
        Box::pin(self.resolve_inline(scope))
    }

    fn resolve_inline<'a>(
        &'a self,
        scope: &'a Scope,
    ) -> impl Future<Output = Result<Self::Values, Error>> + Send + 'a {
        scope.resolve_keyed_async::<T, K>()
    }
}

impl sealed::Sealed for () {}

impl Dependencies for () {
    type Values = ();

    fn keys(&self, _: &mut Vec<ServiceKey>) {}

    fn resolve(&self, _: &Scope) -> Result<Self::Values, Error> {
        Ok(())
    }

    fn resolve_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Self::Values> {
        Box::pin(self.resolve_inline(scope))
    }

    fn resolve_inline<'a>(
        &'a self,
        _: &'a Scope,
    ) -> impl Future<Output = Result<Self::Values, Error>> + Send + 'a {
        std::future::ready(Ok(()))
    }
}

impl<T: ?Sized> sealed::Sealed for Dependency<T> {}

impl<T: ?Sized + Send + Sync + 'static> Dependencies for Dependency<T> {
    type Values = Arc<T>;

    fn keys(&self, keys: &mut Vec<ServiceKey>) {
        keys.push(ServiceKey::of::<T>());
    }

    fn resolve(&self, scope: &Scope) -> Result<Self::Values, Error> {
        scope.resolve()
    }

    fn resolve_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Self::Values> {
        Box::pin(self.resolve_inline(scope))
    }

    fn resolve_inline<'a>(
        &'a self,
        scope: &'a Scope,
    ) -> impl Future<Output = Result<Self::Values, Error>> + Send + 'a {
        scope.resolve_async()
    }
}

impl<A: Dependencies, B: Dependencies> sealed::Sealed for (A, B) {}

impl<A: Dependencies, B: Dependencies> Dependencies for (A, B) {
    type Values = (A::Values, B::Values);

    fn keys(&self, keys: &mut Vec<ServiceKey>) {
        self.0.keys(keys);
        self.1.keys(keys);
    }

    fn resolve(&self, scope: &Scope) -> Result<Self::Values, Error> {
        Ok((self.0.resolve(scope)?, self.1.resolve(scope)?))
    }

    fn resolve_async<'a>(&'a self, scope: &'a Scope) -> ResolveFuture<'a, Self::Values> {
        Box::pin(self.resolve_inline(scope))
    }

    async fn resolve_inline<'a>(&'a self, scope: &'a Scope) -> Result<Self::Values, Error> {
        Ok((
            self.0.resolve_inline(scope).await?,
            self.1.resolve_inline(scope).await?,
        ))
    }
}
