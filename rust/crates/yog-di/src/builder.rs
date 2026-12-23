//! Typed registrations. No user factory receives the resolver.

use std::collections::HashMap;

use crate::graph::{Entry, Graph};
use crate::{Arc, Container, Dependencies, Error, Lifetime, ServiceKey};

/// An isolated composition root until the factory graph is validated.
#[derive(Default)]
pub struct ContainerBuilder {
    entries: Vec<Entry>,
    indexes: HashMap<ServiceKey, usize>,
}

impl ContainerBuilder {
    /// Starts an empty composition root.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an infallible typed factory for the service type `T`.
    ///
    /// The declaration determines the factory's inputs, including trait
    /// object identities, rather than looking them up from inside the factory.
    ///
    /// # Errors
    /// The service already has a registration.
    pub fn register<T, D, F>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Arc<T> + Send + Sync + 'static,
    {
        self.try_register(lifetime, dependencies, move |values| Ok(factory(values)))
    }

    /// Registers a factory that can report an activation error.
    ///
    /// # Errors
    /// The service already has a registration.
    pub fn try_register<T, D, F>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Result<Arc<T>, Error> + Send + Sync + 'static,
    {
        let key = ServiceKey::of::<T>();
        if self.indexes.contains_key(&key) {
            return Err(Error::DuplicateService(key));
        }
        let mut keys = Vec::new();
        dependencies.keys(&mut keys);
        let entry = Entry {
            key,
            lifetime,
            dependencies: keys,
            create: Box::new(move |scope| {
                let values = dependencies.resolve(scope)?;
                let service = factory(values)?;
                Ok(Arc::new(service))
            }),
        };
        self.indexes.insert(key, self.entries.len());
        self.entries.push(entry);
        Ok(self)
    }

    /// Registers an existing instance for reuse by every scope.
    ///
    /// # Errors
    /// The service already has a registration.
    pub fn instance<T>(&mut self, value: Arc<T>) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
    {
        self.register(Lifetime::Singleton, (), move |()| Arc::clone(&value))
    }

    /// Validates dependency completeness, cycles and scope ownership before
    /// producing the immutable graph. Does not run any user factories.
    ///
    /// # Errors
    /// A dependency is absent, cyclic, or a singleton captures a scoped value.
    pub fn build(self) -> Result<Container, Error> {
        Ok(Container::new(Graph::new(self.entries, self.indexes)?))
    }
}
