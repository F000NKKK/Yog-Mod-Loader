//! Shared owner for compiler-generated local and imported object views.
//! Local calls use the same checked dispatch table as the wire handler,
//! without acquiring a host lease or serializing their arguments.
use super::{Bindings, ObjectArguments, ObjectBindings, ObjectStore, ValueArguments};
use crate::RemoteObject;
use std::{any::Any, sync::Arc};
use yog_event::bus::{ObjectLease, OpenObjectSpace};

#[derive(Clone)]
enum Owner {
    Local {
        value: Arc<dyn Any + Send + Sync>,
        bindings: Arc<Bindings>,
        views: Option<Arc<[String]>>,
    },
    Remote(RemoteObject),
}

/// A single instance owner independent of any particular interface. The
/// compiler creates it at an ownership boundary, not for each view or call.
/// It is not a wire value and must never be serialized by Schema.
#[doc(hidden)]
#[derive(Clone)]
pub struct ObjectInstance(Owner);

impl ObjectInstance {
    /// Move a concrete instance into shared local storage exactly once.
    pub fn local<T: Send + Sync + 'static>(value: T, bindings: &ObjectBindings<T>) -> Self {
        Self(Owner::Local {
            value: Arc::new(value),
            bindings: bindings.shared(),
            views: None,
        })
    }

    /// Recover the existing local allocation through a checked live lease.
    pub(super) fn from_entry(entry: &super::Entry) -> Option<Self> {
        Some(Self(Owner::Local {
            value: entry.value.clone(),
            bindings: entry.bindings.clone()?,
            views: Some(entry.views.clone()),
        }))
    }

    pub fn remote(owner: RemoteObject) -> Self {
        Self(Owner::Remote(owner))
    }

    pub fn is_local(&self) -> bool {
        matches!(self.0, Owner::Local { .. })
    }

    pub fn remote_owner(&self) -> Option<&RemoteObject> {
        match &self.0 {
            Owner::Remote(owner) => Some(owner),
            Owner::Local { .. } => None,
        }
    }

    /// Compare local allocations or independently transferred remote leases.
    /// A loopback import identifies a local allocation only through its
    /// live lease in this provider's current generation.
    pub fn same_instance(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Owner::Local { value: a, .. }, Owner::Local { value: b, .. }) => Arc::ptr_eq(a, b),
            (Owner::Remote(a), Owner::Remote(b)) => a.same_instance(b),
            (Owner::Local { value, .. }, Owner::Remote(remote))
            | (Owner::Remote(remote), Owner::Local { value, .. }) => {
                remote.is_from(crate::mod_id())
                    && remote
                        .reference()
                        .is_some_and(|reference| super::__object_store().owns(reference, value))
            }
        }
    }

    pub fn supports_view(&self, contract: &str) -> bool {
        match &self.0 {
            Owner::Local {
                bindings, views, ..
            } => {
                bindings.supports_view(contract)
                    && views
                        .as_ref()
                        .is_none_or(|views| views.iter().any(|view| view == contract))
            }
            Owner::Remote(owner) => owner.supports_view(contract),
        }
    }

    /// Access original concrete storage for a generated local class handle.
    /// A recovered or remote lease is only an interface capability; it must
    /// never be used to acquire concrete implementation access.
    #[doc(hidden)]
    pub fn access_local<T: Send + 'static, R>(
        &self,
        invoke: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let Owner::Local {
            value, views: None, ..
        } = &self.0
        else {
            return None;
        };
        value.downcast_ref::<super::ObjectCell<T>>()?.access(invoke)
    }

    /// Invoke an exact checked slot using the generated request/result type.
    /// Local types must match the table's structural carrier exactly.
    pub fn call_method<A: yog_data::Schema + 'static, R: yog_data::Schema + 'static>(
        &self,
        contract: &str,
        signature: &str,
        args: A,
    ) -> Option<R> {
        self.call_method_with::<ValueArguments<A>, R>(contract, signature, args)
    }

    /// Local arguments never cross the wire or need to implement Schema.
    /// For remote dispatch, keep every composed pin through the reply.
    pub fn call_method_with<C: ObjectArguments, R: yog_data::Schema + 'static>(
        &self,
        contract: &str,
        signature: &str,
        args: C::Local,
    ) -> Option<R> {
        match &self.0 {
            Owner::Local {
                value, bindings, ..
            } => {
                self.supports_view(contract).then_some(())?;
                bindings.call_with(contract, signature, value.as_ref(), || {
                    C::valid(&args).then_some(args)
                })
            }
            Owner::Remote(owner) => {
                let (wire, pin) = C::encode(args)?;
                let answer = owner.call_method(contract, signature, wire);
                drop(pin);
                answer
            }
        }
    }

    /// Export the existing local allocation. An imported instance cannot
    /// be republished as a new provider object: forwarding requires its own
    /// explicit lifetime protocol.
    pub fn publish(&self, contract: &str) -> Option<ObjectLease> {
        self.publish_with(super::__object_store(), contract, || {
            crate::call(&OpenObjectSpace {}).flatten()
        })
    }

    pub(super) fn publish_with(
        &self,
        store: &ObjectStore,
        contract: &str,
        allocate: impl FnOnce() -> Option<i64>,
    ) -> Option<ObjectLease> {
        let Owner::Local {
            value,
            bindings,
            views,
        } = &self.0
        else {
            return None;
        };
        if !self.supports_view(contract) {
            return None;
        }
        let allowed = match views {
            Some(views) => views.iter().map(String::as_str).collect(),
            None => bindings.views(),
        };
        store.publish_erased_with(
            contract,
            value.clone(),
            &allowed,
            Some(bindings.clone()),
            allocate,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ObjectCell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct State {
        count: i32,
        drops: Arc<AtomicUsize>,
    }

    impl Drop for State {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn local_aliases_and_exported_views_pin_one_instance() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut table = ObjectBindings::<ObjectCell<State>>::default();
        assert!(table.view("ICount"));
        assert!(table.view("IWrite"));
        assert!(table.bind_mut("ICount", "ICount::Count():i32", |s, (): ()| s.count));
        assert!(
            table.bind_mut("IWrite", "IWrite::Add(i32):i32", |s, n: i32| {
                s.count += n;
                s.count
            })
        );
        let owner = ObjectInstance::local(
            ObjectCell::new(State {
                count: 0,
                drops: drops.clone(),
            }),
            &table,
        );
        let alias = owner.clone();
        assert!(owner.same_instance(&alias));
        assert_eq!(owner.access_local::<State, _>(|s| s.count), Some(0));
        assert_eq!(
            alias.access_local::<i32, _>(|_| panic!("wrong concrete type")),
            None::<()>
        );
        assert_eq!(
            owner.access_local::<State, _>(|s| {
                s.count += 2;
                assert_eq!(
                    alias.call_method::<_, i32>("ICount", "ICount::Count():i32", ()),
                    None
                );
                s.count
            }),
            Some(2)
        );
        assert_eq!(
            alias.call_method::<_, i32>("ICount", "ICount::Count():i32", ()),
            Some(2)
        );
        assert_eq!(
            owner.access_local::<State, _>(|s| {
                s.count = 0;
            }),
            Some(())
        );
        assert!(!table.view("Other"));
        assert!(!owner.supports_view("Other"));
        assert_eq!(
            owner.call_method::<_, i64>("IWrite", "IWrite::Add(i32):i32", 1i32),
            None
        );
        let store = ObjectStore::new();
        assert!(
            owner
                .publish_with(&store, "Other", || panic!("invalid view"))
                .is_none()
        );
        let count = owner.publish_with(&store, "ICount", || Some(3)).unwrap();
        let write = alias
            .publish_with(&store, "IWrite", || panic!("already open"))
            .unwrap();
        assert_eq!(count.object, write.object);
        let recovered = {
            let state = store.0.lock();
            let super::super::State::Live(live) = &*state else {
                panic!("opened store")
            };
            ObjectInstance::from_entry(live.entry(&count).unwrap()).unwrap()
        };
        assert!(owner.same_instance(&recovered));
        assert_eq!(
            recovered.access_local::<State, _>(|_| panic!("lease cannot access concrete storage")),
            None::<()>
        );
        assert_eq!(
            recovered.call_method::<_, i32>("ICount", "ICount::Count():i32", ()),
            Some(0)
        );
        drop(recovered);
        assert_eq!(
            alias.call_method::<_, i32>("IWrite", "IWrite::Add(i32):i32", 3i32),
            Some(3)
        );
        assert_eq!(
            store.call_bound::<_, i32>(&write, "IWrite", "IWrite::Add(i32):i32", 4i32),
            Some(7)
        );
        assert_eq!(
            owner.call_method::<_, i32>("ICount", "ICount::Count():i32", ()),
            Some(7)
        );
        drop(owner);
        drop(alias);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        assert!(store.release(&count));
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        assert!(store.release(&write));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
}
