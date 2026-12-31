//! Consumer-side ownership of transferred object leases. Generated typed
//! proxies share this mechanism, regardless of the interface's methods.

use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use yog_event::bus::ObjectLease;
use yog_sync::Mutex;

type Key = (i64, i64);
type Release = dyn Fn(&str, &ObjectLease) + Send + Sync;
type Entries = HashMap<Key, Weak<Entry>>;

struct Entry {
    scope: Weak<RemoteScope>,
    address: String,
    reference: ObjectLease,
    release: Arc<Release>,
    closed: AtomicBool,
}

impl Entry {
    fn key(&self) -> Key {
        (self.reference.space, self.reference.lease)
    }

    fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        // Keep the weak index entry during release so a concurrent duplicate
        // cannot resurrect it. Never dispatch under the registry lock.
        (self.release)(&self.address, &self.reference);
        if let Some(scope) = self.scope.upgrade() {
            let mut entries = scope.entries.lock();
            if let Some(entries) = entries.as_mut()
                && entries
                    .get(&self.key())
                    .is_some_and(|entry| std::ptr::eq(entry.as_ptr(), self))
            {
                entries.remove(&self.key());
            }
        }
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.close();
    }
}

/// Internal shared ownership for one transferred lease. A local clone
/// does not make another remote lease; a remote retain is a different
/// transferred lease and gets independently managed.
#[derive(Clone)]
pub struct RemoteObjectLease(Arc<Entry>);

impl RemoteObjectLease {
    pub fn reference(&self) -> Option<&ObjectLease> {
        (!self.0.closed.load(Ordering::Acquire)).then_some(&self.0.reference)
    }

    /// Invoke a generated member through the common typed request frame.
    /// The caller's outer Option denotes transport/admission failure, even
    /// when the declared method itself returns an optional value.
    #[doc(hidden)]
    pub fn call_method<A: yog_data::Schema, R: yog_data::Schema>(
        &self,
        provider: &str,
        signature: &str,
        args: A,
    ) -> Option<R> {
        if self.0.address != yog_ids::join(provider, yog_ids::object_lease::RELEASE) {
            return None;
        }
        let reference = self.reference()?;
        let address = yog_ids::object_method_address(provider, &reference.contract, signature)?;
        use crate::messages::service::call_at;
        use crate::mods::registry::global_api;
        use yog_event::Message;
        if global_api().is_null() {
            return None;
        }
        let request = crate::ObjectCall {
            reference: reference.clone(),
            args,
        };
        let address = yog_event::resolve(&address);
        let reply = request.with_bytes(|payload| call_at(address, payload))?;
        R::from_bytes(&reply)
    }

    /// Generated casts ask the provider for a separate, authorized view.
    /// Local aliases of the original lease remain independently usable.
    #[doc(hidden)]
    pub fn retain_view(&self, provider: &str, contract: &str) -> Option<Self> {
        if self.0.address != yog_ids::join(provider, yog_ids::object_lease::RELEASE)
            || contract.is_empty()
        {
            return None;
        }
        Self::retain_reference(provider, self.reference()?, contract)
    }

    /// Retain a caller-owned reference without adopting or releasing its
    /// existing lease. Forwarded object arguments use this same operation.
    pub(super) fn retain_reference(
        provider: &str,
        reference: &ObjectLease,
        contract: &str,
    ) -> Option<Self> {
        use crate::messages::service::call_at;
        use crate::mods::registry::global_api;
        use yog_event::Message;
        if !yog_ids::valid_namespace(provider)
            || reference.space <= 0
            || reference.object <= 0
            || reference.lease <= 0
            || contract.is_empty()
            || reference.contract.is_empty()
            || global_api().is_null()
        {
            return None;
        }
        let request = crate::ObjectCall {
            reference: reference.clone(),
            args: contract.to_owned(),
        };
        let address = yog_event::resolve(&yog_ids::join(provider, yog_ids::object_lease::VIEW));
        let reply = request.with_bytes(|payload| call_at(address, payload))?;
        let owned = Option::<ObjectLease>::from_bytes(&reply)??;
        if owned.space != reference.space
            || owned.object != reference.object
            || owned.lease == reference.lease
            || owned.contract != contract
        {
            return None;
        }
        Self::adopt_provider(provider, owned)
    }

    /// Releases the transport reference, not the user object's Dispose().
    /// Local aliases become closed together.
    pub fn close(&self) {
        self.0.close();
    }

    /// Adopt using the provider namespace and the shared lifetime route.
    /// Generated imports need neither a per-interface release address nor
    /// knowledge of the provider's implementation.
    pub fn adopt_provider(provider: &str, reference: ObjectLease) -> Option<Self> {
        if !yog_ids::valid_namespace(provider) {
            return None;
        }
        Self::adopt(
            &yog_ids::join(provider, yog_ids::object_lease::RELEASE),
            reference,
        )
    }

    /// The generated import supplies its provider's shared release route.
    /// The reference must be an owned lease received from that provider,
    /// not a borrowed argument or a manufactured wire token.
    pub fn adopt(address: &str, reference: ObjectLease) -> Option<Self> {
        REMOTE.adopt(address, reference)
    }
}

/// A generated proxy owns an object instance, not an interface. The initial
/// transfer and any lazily acquired receiver views belong to this shared
/// owner. Local aliases clone the owner rather than retaining each view.
#[derive(Clone)]
pub struct RemoteObject(Arc<ObjectOwner>);

struct ObjectOwner {
    provider: String,
    root: RemoteObjectLease,
    views: Mutex<HashMap<String, RemoteObjectLease>>,
}

impl RemoteObject {
    /// Adopt an owned transfer from this exact provider. A view is not a
    /// separate object identity; the provider's space and object identify it.
    #[doc(hidden)]
    pub fn adopt(provider: &str, reference: ObjectLease) -> Option<Self> {
        Some(Self::from_owned_lease(
            provider,
            RemoteObjectLease::adopt_provider(provider, reference)?,
        ))
    }

    fn from_owned_lease(provider: &str, root: RemoteObjectLease) -> Self {
        Self(Arc::new(ObjectOwner {
            provider: provider.to_owned(),
            root,
            views: Mutex::new(HashMap::new()),
        }))
    }

    /// Receive authority independently of the sender's live argument.
    pub(super) fn retain_argument(
        provider: &str,
        reference: &ObjectLease,
        contract: &str,
    ) -> Option<Self> {
        let root = RemoteObjectLease::retain_reference(provider, reference, contract)?;
        Some(Self::from_owned_lease(provider, root))
    }

    pub(super) fn argument_view(&self, contract: &str) -> Option<(&str, RemoteObjectLease)> {
        Some((&self.0.provider, self.view(contract)?))
    }

    /// Receive an owned object from an ordinary exported function. The
    /// compiler supplies the provider and exact closed result contract.
    /// No user code needs to handle lease tokens.
    #[doc(hidden)]
    pub fn receive_export<A: yog_data::Schema>(
        provider: &str,
        name: &str,
        contract: &str,
        args: &A,
    ) -> Option<Self> {
        Self::valid_export(provider, name, contract).then_some(())?;
        let reference = crate::call_export(provider, name, args)?;
        Self::accept_export(provider, contract, reference)
    }

    /// Keep a valid nullable result separate from transport or contract
    /// failure, just as ordinary typed imports do.
    #[doc(hidden)]
    pub fn receive_optional_export<A: yog_data::Schema>(
        provider: &str,
        name: &str,
        contract: &str,
        args: &A,
    ) -> Option<Option<Self>> {
        Self::valid_export(provider, name, contract).then_some(())?;
        match crate::call_export::<_, Option<ObjectLease>>(provider, name, args)? {
            Some(reference) => Some(Some(Self::accept_export(provider, contract, reference)?)),
            None => Some(None),
        }
    }

    fn valid_export(provider: &str, name: &str, contract: &str) -> bool {
        yog_ids::valid_namespace(provider)
            && !name.is_empty()
            && !name.contains(':')
            && !contract.is_empty()
            && !contract.contains('$')
    }

    fn accept_export(provider: &str, contract: &str, reference: ObjectLease) -> Option<Self> {
        // Adopt before checking the result contract: a newly transferred
        // wrong view must still be released. The shared lease registry
        // protects any independently held exact alias from premature release.
        let owner = Self::adopt(provider, reference)?;
        (owner.reference()?.contract == contract).then_some(owner)
    }

    /// Independently transferred aliases may own different leases, yet
    /// compare as the same live instance across all their interface views.
    #[doc(hidden)]
    pub fn same_instance(&self, other: &Self) -> bool {
        self.0.provider == other.0.provider
            && matches!((self.reference(), other.reference()), (Some(a), Some(b))
                if a.space == b.space && a.object == b.object)
    }

    #[doc(hidden)]
    pub fn reference(&self) -> Option<&ObjectLease> {
        self.0.root.reference()
    }

    fn view(&self, contract: &str) -> Option<RemoteObjectLease> {
        if self.reference()?.contract == contract {
            return Some(self.0.root.clone());
        }
        if let Some(view) = self.0.views.lock().get(contract).cloned() {
            return view.reference().is_some().then_some(view);
        }
        // Never call a provider or release a racing retained lease while
        // holding the proxy cache lock. Provider code may reenter the host.
        let acquired = self.0.root.retain_view(&self.0.provider, contract)?;
        let chosen = self
            .0
            .views
            .lock()
            .entry(contract.to_owned())
            .or_insert_with(|| acquired.clone())
            .clone();
        drop(acquired);
        chosen.reference().is_some().then_some(chosen)
    }

    /// Generated dependency bindings may only use their own provider's owner.
    #[doc(hidden)]
    pub fn is_from(&self, provider: &str) -> bool {
        self.0.provider == provider
    }

    /// A cast asks for the exact closed receiver, only if not already held.
    /// No new user object or independent state is constructed.
    #[doc(hidden)]
    pub fn supports_view(&self, contract: &str) -> bool {
        self.view(contract).is_some()
    }

    /// The caller selects the receiver and its fully qualified declaring
    /// slot separately. All views share the same remote instance.
    #[doc(hidden)]
    pub fn call_method<A: yog_data::Schema, R: yog_data::Schema>(
        &self,
        receiver: &str,
        signature: &str,
        args: A,
    ) -> Option<R> {
        self.view(receiver)?
            .call_method(&self.0.provider, signature, args)
    }
}

struct RemoteScope {
    entries: Mutex<Option<Entries>>,
    release: Arc<Release>,
}

impl RemoteScope {
    fn new(release: impl Fn(&str, &ObjectLease) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            entries: Mutex::new(Some(HashMap::new())),
            release: Arc::new(release),
        })
    }

    fn adopt(self: &Arc<Self>, address: &str, reference: ObjectLease) -> Option<RemoteObjectLease> {
        if address.is_empty()
            || reference.space <= 0
            || reference.object <= 0
            || reference.lease <= 0
            || reference.contract.is_empty()
        {
            return None;
        }
        let key = (reference.space, reference.lease);
        let mut guard = self.entries.lock();
        let Some(entries) = guard.as_mut() else {
            // Transfer happened after the consumer generation retired.
            // Return it to its provider rather than leaking it.
            drop(guard);
            (self.release)(address, &reference);
            return None;
        };
        if let Some(existing) = entries.get(&key) {
            // Do not resurrect a lease whose final local owner is releasing
            // it, or let a different contract/address alias that lease.
            let entry = existing.upgrade()?;
            let matches = entry.reference == reference
                && entry.address == address
                && !entry.closed.load(Ordering::Acquire);
            drop(guard);
            return matches.then_some(RemoteObjectLease(entry));
        }
        let entry = Arc::new(Entry {
            scope: Arc::downgrade(self),
            address: address.to_owned(),
            reference,
            release: Arc::clone(&self.release),
            closed: AtomicBool::new(false),
        });
        entries.insert(key, Arc::downgrade(&entry));
        Some(RemoteObjectLease(entry))
    }

    fn close(&self) {
        let entries = self.entries.lock().take();
        if let Some(entries) = entries {
            for entry in entries.values().filter_map(Weak::upgrade) {
                entry.close();
            }
        }
    }
}

static REMOTE: LazyLock<Arc<RemoteScope>> = LazyLock::new(|| {
    use yog_event::Message;
    RemoteScope::new(|address, reference| {
        if crate::mods::registry::global_api().is_null() {
            return;
        }
        let _ = reference.with_bytes(|payload| {
            crate::messages::service::call_at(yog_event::resolve(address), payload)
        });
    })
});

pub(crate) fn close_remote_objects() {
    REMOTE.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn lease(id: i64) -> ObjectLease {
        ObjectLease {
            space: 4,
            object: 5,
            lease: id,
            contract: "Demo.IEnumerator<Demo.Row>".into(),
        }
    }

    #[test]
    fn local_aliases_release_once_and_remote_leases_are_independent() {
        let released = Arc::new(Mutex::new(Vec::new()));
        let log = released.clone();
        let scope = RemoteScope::new(move |address, reference| {
            assert_eq!(address, "probe:release");
            log.lock().push(reference.lease);
        });
        let a = scope.adopt("probe:release", lease(1)).unwrap();
        let b = a.clone();
        let c = scope.adopt("probe:release", lease(1)).unwrap();
        let separate = scope.adopt("probe:release", lease(2)).unwrap();
        let forged = ObjectLease {
            contract: "Demo.Other".into(),
            ..lease(1)
        };
        assert!(scope.adopt("probe:release", forged).is_none());
        assert!(scope.adopt("other:release", lease(1)).is_none());
        drop(a);
        drop(b);
        assert!(released.lock().is_empty());
        drop(c);
        assert_eq!(*released.lock(), [1]);
        separate.close();
        separate.close();
        assert!(separate.reference().is_none());
        drop(separate);
        assert_eq!(*released.lock(), [1, 2]);
        assert!(scope.entries.lock().as_ref().unwrap().is_empty());
    }

    #[test]
    fn retirement_revokes_outstanding_aliases_and_late_transfers() {
        let released = Arc::new(Mutex::new(Vec::new()));
        let log = released.clone();
        let scope = RemoteScope::new(move |_, reference| log.lock().push(reference.lease));
        let a = scope.adopt("probe:release", lease(1)).unwrap();
        let alias = a.clone();
        let b = scope.adopt("probe:release", lease(2)).unwrap();
        scope.close();
        assert!(a.reference().is_none());
        assert!(alias.reference().is_none());
        assert!(b.reference().is_none());
        assert!(scope.adopt("probe:release", lease(3)).is_none());
        drop((a, alias, b));
        scope.close();
        let mut values = released.lock().clone();
        values.sort_unstable();
        assert_eq!(values, [1, 2, 3]);
    }

    #[test]
    fn concurrent_close_releases_exactly_once_and_can_reenter_scope() {
        let count = Arc::new(AtomicUsize::new(0));
        let holder = Arc::new(Mutex::new(Weak::<RemoteScope>::new()));
        let copy = count.clone();
        let weak = holder.clone();
        let scope = RemoteScope::new(move |_, _| {
            copy.fetch_add(1, Ordering::Relaxed);
            if let Some(scope) = weak.lock().upgrade() {
                scope.close();
            }
        });
        *holder.lock() = Arc::downgrade(&scope);
        let a = scope.adopt("probe:release", lease(1)).unwrap();
        std::thread::scope(|s| {
            for _ in 0..16 {
                let alias = a.clone();
                s.spawn(move || alias.close());
            }
        });
        drop(a);
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }
}
