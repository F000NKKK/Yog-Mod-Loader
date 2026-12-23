//! Closed, composable type declarations for a factory's inputs.

use std::marker::PhantomData;

use crate::{Arc, Error, Scope, ServiceKey};

mod sealed {
    pub trait Sealed {}
}

/// The declared inputs of a factory, represented by unit, a dependency or
/// a nested pair of dependency sets. Factories receive these typed handles,
/// never a container or service locator.
pub trait Dependencies: sealed::Sealed + Send + Sync + 'static {
    /// The types passed to the factory.
    type Values;

    #[doc(hidden)]
    fn keys(&self, keys: &mut Vec<ServiceKey>);

    #[doc(hidden)]
    fn resolve(&self, scope: &Scope) -> Result<Self::Values, Error>;
}

/// A dependency on the service type `T`.
pub struct Dependency<T: ?Sized>(PhantomData<fn() -> T>);

/// Declares a typed service input to a registration.
#[must_use]
pub fn dependency<T: ?Sized + Send + Sync + 'static>() -> Dependency<T> {
    Dependency(PhantomData)
}

impl sealed::Sealed for () {}

impl Dependencies for () {
    type Values = ();

    fn keys(&self, _: &mut Vec<ServiceKey>) {}

    fn resolve(&self, _: &Scope) -> Result<Self::Values, Error> {
        Ok(())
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
}
