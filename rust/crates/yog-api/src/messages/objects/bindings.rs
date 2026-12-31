//! Immutable, reusable dispatch tables generated for concrete object types.
//! No wire encoding or concrete implementation type is part of the route.

use std::{any::Any, collections::HashMap, marker::PhantomData, sync::Arc};

use super::ObjectCell;

type Erased = dyn Any + Send + Sync;
type Slot = Box<Erased>;
type View = HashMap<String, Slot>;
type Invoke<A, R> = dyn Fn(&Erased, A) -> Option<R> + Send + Sync;
struct Member<A, R>(Box<Invoke<A, R>>);

#[derive(Default)]
pub(super) struct Bindings(HashMap<String, View>);

impl Bindings {
    pub(super) fn supports_view(&self, contract: &str) -> bool {
        self.0.contains_key(contract)
    }

    pub(super) fn views(&self) -> Vec<&str> {
        self.0.keys().map(String::as_str).collect()
    }

    pub(super) fn call_with<A: 'static, R: 'static>(
        &self,
        contract: &str,
        signature: &str,
        object: &Erased,
        decode: impl FnOnce() -> Option<A>,
    ) -> Option<R> {
        let member = self
            .0
            .get(contract)?
            .get(signature)?
            .downcast_ref::<Member<A, R>>()?;
        (member.0)(object, decode()?)
    }
}

/// Internal generator input for an instance's implemented closed views.
/// The concrete type is checked before a typed method can be registered.
/// While any published object uses it, the table cannot be edited.
#[doc(hidden)]
pub struct ObjectBindings<T> {
    inner: Arc<Bindings>,
    owner: PhantomData<fn() -> T>,
}

impl<T: Send + Sync + 'static> Default for ObjectBindings<T> {
    fn default() -> Self {
        Self {
            inner: Arc::new(Bindings::default()),
            owner: PhantomData,
        }
    }
}

impl<T: Send + Sync + 'static> ObjectBindings<T> {
    /// Declare an implemented view, including an empty marker interface.
    pub fn view(&mut self, contract: &str) -> bool {
        if contract.is_empty() || contract.contains('$') {
            return false;
        }
        let Some(inner) = Arc::get_mut(&mut self.inner) else {
            return false;
        };
        if inner.0.contains_key(contract) {
            return false;
        }
        inner.0.insert(contract.to_owned(), HashMap::new());
        true
    }

    /// Bind one canonical slot of an already declared receiver view.
    pub fn bind<A: 'static, R: 'static>(
        &mut self,
        contract: &str,
        signature: &str,
        invoke: impl Fn(&T, A) -> R + Send + Sync + 'static,
    ) -> bool {
        self.bind_checked(contract, signature, move |object, args| {
            Some(invoke(object, args))
        })
    }

    fn bind_checked<A: 'static, R: 'static>(
        &mut self,
        contract: &str,
        signature: &str,
        invoke: impl Fn(&T, A) -> Option<R> + Send + Sync + 'static,
    ) -> bool {
        if signature.is_empty() || signature.contains('$') {
            return false;
        }
        let Some(view) = Arc::get_mut(&mut self.inner).and_then(|b| b.0.get_mut(contract)) else {
            return false;
        };
        if view.contains_key(signature) {
            return false;
        }
        view.insert(
            signature.to_owned(),
            Box::new(Member::<A, R>(Box::new(move |object, args| {
                invoke(object.downcast_ref::<T>()?, args)
            }))),
        );
        true
    }

    pub(super) fn views(&self) -> Vec<&str> {
        self.inner.views()
    }

    pub(super) fn shared(&self) -> Arc<Bindings> {
        self.inner.clone()
    }
}

impl<T: Send + 'static> ObjectBindings<ObjectCell<T>> {
    /// Register a synchronous method on the one owned instance. The outer
    /// transport failure stays distinct from a legitimate nullable result.
    pub fn bind_mut<A: 'static, R: 'static>(
        &mut self,
        contract: &str,
        signature: &str,
        invoke: impl Fn(&mut T, A) -> R + Send + Sync + 'static,
    ) -> bool {
        self.bind_checked(contract, signature, move |object, args| {
            object.access(|value| invoke(value, args))
        })
    }
    /// A generated argument adapter may refuse an invalid borrowed view
    /// before entering the authored method.
    #[doc(hidden)]
    pub fn bind_mut_checked<A: 'static, R: 'static>(
        &mut self,
        contract: &str,
        signature: &str,
        invoke: impl Fn(&mut T, A) -> Option<R> + Send + Sync + 'static,
    ) -> bool {
        self.bind_checked(contract, signature, move |object, args| {
            object.access(|value| invoke(value, args)).flatten()
        })
    }
}
