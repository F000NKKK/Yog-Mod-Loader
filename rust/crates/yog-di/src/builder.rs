//! Typed registrations. No user factory receives the resolver.

use std::{collections::HashMap, future::Future};

use crate::graph::{Entry, Graph};
use crate::{Arc, Container, Dependencies, Error, Lifetime, Module, ServiceKey};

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
        self.register_at(ServiceKey::of::<T>(), lifetime, dependencies, factory)
    }

    /// Registers another implementation of the same service under a type qualifier.
    /// # Errors
    /// The exact service/qualifier pair was already registered.
    pub fn register_keyed<T, K, D, F>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        K: ?Sized + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Arc<T> + Send + Sync + 'static,
    {
        self.try_register_keyed::<T, K, _, _>(lifetime, dependencies, move |values| {
            Ok(factory(values))
        })
    }

    /// Registers a fallible factory for the exact typed qualifier.
    /// # Errors
    /// The exact service/qualifier pair was already registered.
    pub fn try_register_keyed<T, K, D, F>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        K: ?Sized + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Result<Arc<T>, Error> + Send + Sync + 'static,
    {
        self.register_at(ServiceKey::keyed::<T, K>(), lifetime, dependencies, factory)
    }

    fn register_at<T, D, F>(
        &mut self,
        key: ServiceKey,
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
            key,
            lifetime,
            cache_index: 0,
            dependencies: keys,
            create: Some(Box::new(move |scope| {
                let (dependencies, factory) = sync.as_ref();
                let service = factory(dependencies.resolve(scope)?)?;
                Ok(Arc::new(service))
            })),
            dispose: None,
            create_async: Box::new(move |scope| {
                let shared = Arc::clone(&shared);
                Box::pin(async move {
                    let (dependencies, factory) = shared.as_ref();
                    let service = factory(dependencies.resolve_inline(scope).await?)?;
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
        self.register_async_at(ServiceKey::of::<T>(), lifetime, dependencies, factory)
    }

    /// Registers an asynchronous factory for the exact typed qualifier.
    /// # Errors
    /// The exact service/qualifier pair was already registered.
    pub fn register_keyed_async<T, K, D, F, Fut>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        K: ?Sized + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Arc<T>> + Send + 'static,
    {
        self.try_register_keyed_async::<T, K, _, _, _>(lifetime, dependencies, move |values| {
            let future = factory(values);
            async move { Ok(future.await) }
        })
    }

    /// Registers a fallible asynchronous factory for the typed qualifier.
    /// # Errors
    /// The exact service/qualifier pair was already registered.
    pub fn try_register_keyed_async<T, K, D, F, Fut>(
        &mut self,
        lifetime: Lifetime,
        dependencies: D,
        factory: F,
    ) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        K: ?Sized + 'static,
        D: Dependencies,
        F: Fn(D::Values) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Arc<T>, Error>> + Send + 'static,
    {
        self.register_async_at(ServiceKey::keyed::<T, K>(), lifetime, dependencies, factory)
    }

    fn register_async_at<T, D, F, Fut>(
        &mut self,
        key: ServiceKey,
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
            key,
            lifetime,
            cache_index: 0,
            dependencies: keys,
            create: None,
            dispose: None,
            create_async: Box::new(move |scope| {
                let shared = Arc::clone(&shared);
                Box::pin(async move {
                    let (dependencies, factory) = shared.as_ref();
                    let service = factory(dependencies.resolve_inline(scope).await?).await?;
                    Ok(Arc::new(service) as crate::graph::Erased)
                })
            }),
        })
    }

    /// Attach explicit asynchronous teardown to a registered scoped or
    /// singleton service. It runs only if that lifetime activated the value.
    /// The callback receives the original typed Arc, and may release logical
    /// resources without changing ordinary Arc ownership.
    ///
    /// # Errors
    /// The registration is absent, transient, or already has a disposer.
    pub fn on_dispose_async<T, F, Fut>(&mut self, dispose: F) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        F: Fn(Arc<T>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.dispose_at(ServiceKey::of::<T>(), dispose)
    }

    /// Attaches cleanup only to the exact qualified cached service.
    /// # Errors
    /// Missing registration, transient lifetime, or duplicate disposer.
    pub fn on_dispose_keyed_async<T, K, F, Fut>(&mut self, dispose: F) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        K: ?Sized + 'static,
        F: Fn(Arc<T>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.dispose_at(ServiceKey::keyed::<T, K>(), dispose)
    }

    fn dispose_at<T, F, Fut>(&mut self, key: ServiceKey, dispose: F) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        F: Fn(Arc<T>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        let index = self
            .indexes
            .get(&key)
            .copied()
            .ok_or(Error::MissingService {
                service: key,
                required_by: None,
            })?;
        let entry = &mut self.entries[index];
        if entry.lifetime == Lifetime::Transient {
            return Err(Error::TransientDisposer(key));
        }
        if entry.dispose.is_some() {
            return Err(Error::DuplicateDisposer(key));
        }
        entry.dispose = Some(Box::new(move |erased| {
            match erased.downcast_ref::<Arc<T>>().cloned() {
                Some(service) => Box::pin(dispose(service)),
                None => Box::pin(async move { Err(Error::TypeMismatch(key)) }),
            }
        }));
        Ok(self)
    }

    fn add(&mut self, entry: Entry) -> Result<&mut Self, Error> {
        if self.indexes.contains_key(&entry.key) {
            return Err(Error::DuplicateService(entry.key));
        }
        self.indexes.insert(entry.key, self.entries.len());
        self.entries.push(entry);
        Ok(self)
    }

    /// Load a feature's registrations into an isolated staging builder,
    /// then merge them only after the entire module succeeds. The existing
    /// dependency graph is validated once, at build, so modules may depend
    /// on services registered later. A nested module is another staged merge.
    ///
    /// # Errors
    /// The module failed or any staged service overlaps a registration.
    pub fn register_module<M: Module + ?Sized>(&mut self, module: &M) -> Result<&mut Self, Error> {
        let mut staging = Self::new();
        module.load(&mut staging)?;
        if self.entries.is_empty() {
            // The first module already owns the complete descriptor storage.
            *self = staging;
            return Ok(self);
        }
        for entry in &staging.entries {
            if self.indexes.contains_key(&entry.key) {
                return Err(Error::DuplicateService(entry.key));
            }
        }
        self.entries.reserve(staging.entries.len());
        self.indexes.reserve(staging.entries.len());
        for entry in staging.entries {
            self.indexes.insert(entry.key, self.entries.len());
            self.entries.push(entry);
        }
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

    /// Registers an existing instance for the specified type qualifier.
    /// # Errors
    /// The exact service/qualifier pair was already registered.
    pub fn keyed_instance<T, K>(&mut self, value: Arc<T>) -> Result<&mut Self, Error>
    where
        T: ?Sized + Send + Sync + 'static,
        K: ?Sized + 'static,
    {
        self.register_keyed::<T, K, _, _>(Lifetime::Singleton, (), move |()| Arc::clone(&value))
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
