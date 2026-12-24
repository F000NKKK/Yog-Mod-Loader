//! Typed registrations. No user factory receives the resolver.

use std::{collections::HashMap, future::Future};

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
        let mut keys = Vec::new();
        dependencies.keys(&mut keys);
        let shared = Arc::new((dependencies, factory));
        let sync = Arc::clone(&shared);
        self.add(Entry {
            key: ServiceKey::of::<T>(),
            lifetime,
            dependencies: keys,
            create: Some(Box::new(move |scope| {
                let (dependencies, factory) = sync.as_ref();
                let service = factory(dependencies.resolve(scope)?)?;
                Ok(Arc::new(service))
            })),
            create_async: Box::new(move |scope| {
                let shared = Arc::clone(&shared);
                Box::pin(async move {
                    let (dependencies, factory) = shared.as_ref();
                    let service = factory(dependencies.resolve_async(scope).await?)?;
                    Ok(Arc::new(service) as crate::graph::Erased)
                })
            }),
        })
    }

    /// Registers a factory whose work can suspend. Callers must use
    /// `Scope::resolve_async` for it and any service depending on it.
    ///
    /// # Errors
    /// The service already has a registration.
    pub fn register_async<T, D, F, Fut>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Arc<T>> + Send + 'static,
    {
        self.try_register_async(lifetime, dependencies, move |values| {
            let future = factory(values);
            async move { Ok(future.await) }
        })
    }

    /// Registers fallible asynchronous activation. A failed or cancelled
    /// activation is not cached; another caller can retry.
    ///
    /// # Errors
    /// The service already has a registration.
    pub fn try_register_async<T, D, F, Fut>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Arc<T>, Error>> + Send + 'static,
    {
        let mut keys = Vec::new();
        dependencies.keys(&mut keys);
        let shared = Arc::new((dependencies, factory));
        self.add(Entry {
            key: ServiceKey::of::<T>(),
            lifetime,
            dependencies: keys,
            create: None,
            create_async: Box::new(move |scope| {
                let shared = Arc::clone(&shared);
                Box::pin(async move {
                    let (dependencies, factory) = shared.as_ref();
                    let service = factory(dependencies.resolve_async(scope).await?).await?;
                    Ok(Arc::new(service) as crate::graph::Erased)
                })
            }),
        })
    }

    fn add(&mut self, entry: Entry) -> Result<&mut Self, Error> {
        if self.indexes.contains_key(&entry.key) {
            return Err(Error::DuplicateService(entry.key));
        }
        self.indexes.insert(entry.key, self.entries.len());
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
