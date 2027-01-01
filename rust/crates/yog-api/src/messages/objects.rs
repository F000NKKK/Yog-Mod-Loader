//! Generation-local ownership for generated object/interface exports.
//! No Rust pointer, TypeId or allocator ownership crosses the ABI.

use std::{any::Any, collections::HashMap, sync::Arc};

mod argument;
pub use argument::ObjectArgumentGuard;
mod bindings;
mod cell;
mod codec;
pub use codec::{
    ListArguments, LiveArgument, MapArguments, ObjectArguments, ObjectContract, OptionalArgument,
    PairArguments, ValueArguments,
};
mod instance;
use bindings::Bindings;
pub use bindings::ObjectBindings;
pub use cell::ObjectCell;
pub use instance::ObjectInstance;
use yog_event::bus::{ObjectLease, OpenObjectSpace};
use yog_sync::Mutex;

struct Entry {
    object: i64,
    contract: String,
    views: Arc<[String]>,
    value: Arc<dyn Any + Send + Sync>,
    bindings: Option<Arc<Bindings>>,
}

// Local identity only: the address is never serialized. A strong lease
// pins the allocation until its identity index is removed.
fn identity(value: &Arc<dyn Any + Send + Sync>) -> usize {
    Arc::as_ptr(value).cast::<()>() as usize
}

struct Identity {
    object: i64,
    leases: usize,
    bindings: Option<Arc<Bindings>>,
}

struct Live {
    space: i64,
    next: i64,
    leases: HashMap<i64, Arc<Entry>>,
    identities: HashMap<usize, Identity>,
}

impl Live {
    fn next_id(&mut self) -> Option<i64> {
        let id = self.next;
        self.next = id.checked_add(1)?;
        Some(id)
    }

    fn entry(&self, reference: &ObjectLease) -> Option<&Arc<Entry>> {
        if reference.space != self.space {
            return None;
        }
        let entry = self.leases.get(&reference.lease)?;
        (entry.object == reference.object && entry.contract == reference.contract).then_some(entry)
    }

    fn lease(&mut self, entry: Arc<Entry>) -> Option<ObjectLease> {
        let lease = self.next_id()?;
        let reference = ObjectLease {
            space: self.space,
            object: entry.object,
            lease,
            contract: entry.contract.clone(),
        };
        self.identities.get_mut(&identity(&entry.value))?.leases += 1;
        self.leases.insert(lease, entry);
        Some(reference)
    }

    fn remove(&mut self, reference: &ObjectLease) -> Option<Arc<Entry>> {
        self.entry(reference)?;
        let entry = self.leases.remove(&reference.lease)?;
        let key = identity(&entry.value);
        let object = self.identities.get_mut(&key).expect("live identity");
        object.leases -= 1;
        if object.leases == 0 {
            self.identities.remove(&key);
        }
        Some(entry)
    }
}

enum State {
    Unopened,
    Live(Live),
    Closed,
}

/// Internal implementation used by generated providers, one per generation.
pub struct ObjectStore(Mutex<State>);

impl ObjectStore {
    const fn new() -> Self {
        Self(Mutex::new(State::Unopened))
    }

    fn open(&self, allocate: impl FnOnce() -> Option<i64>) -> Option<()> {
        match &*self.0.lock() {
            State::Live(_) => return Some(()),
            State::Closed => return None,
            State::Unopened => {}
        }
        // Never enter the host while holding the object lock.
        let space = allocate().filter(|space| *space > 0)?;
        let mut state = self.0.lock();
        match &*state {
            State::Closed => return None,
            State::Live(_) => {}
            State::Unopened => {
                *state = State::Live(Live {
                    space,
                    next: 1,
                    leases: HashMap::new(),
                    identities: HashMap::new(),
                });
            }
        }
        Some(())
    }

    /// Publish an owned live implementation under a closed contract.
    /// Use publish_shared for an already-owned reference implementation.
    /// A generation-local object is never sent over the bus.
    pub fn publish<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: T,
    ) -> Option<ObjectLease> {
        self.publish_with(contract, value, || {
            crate::call(&OpenObjectSpace {}).flatten()
        })
    }

    fn publish_with<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: T,
        allocate: impl FnOnce() -> Option<i64>,
    ) -> Option<ObjectLease> {
        self.publish_shared_with(contract, Arc::new(value), allocate)
    }

    /// Export the same concrete instance under an explicitly supplied closed
    /// contract. Concurrent leases of that instance share its object ID,
    /// even across different interfaces. The contract still belongs to
    /// each individual lease.
    pub fn publish_shared<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: Arc<T>,
    ) -> Option<ObjectLease> {
        self.publish_shared_with(contract, value, || {
            crate::call(&OpenObjectSpace {}).flatten()
        })
    }

    fn publish_shared_with<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: Arc<T>,
        allocate: impl FnOnce() -> Option<i64>,
    ) -> Option<ObjectLease> {
        self.publish_shared_views_with(contract, value, &[], allocate)
    }

    /// Export one concrete instance with the closed contracts that this
    /// particular transfer is allowed to expose. Other leases of the same
    /// instance cannot broaden these permissions.
    #[doc(hidden)]
    pub fn publish_shared_views<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: Arc<T>,
        views: &[&str],
    ) -> Option<ObjectLease> {
        self.publish_shared_views_with(contract, value, views, || {
            crate::call(&OpenObjectSpace {}).flatten()
        })
    }

    fn publish_shared_views_with<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: Arc<T>,
        views: &[&str],
        allocate: impl FnOnce() -> Option<i64>,
    ) -> Option<ObjectLease> {
        self.publish_shared_bound_with(contract, value, views, None, allocate)
    }

    /// Publish an instance with generated member implementations. A route
    /// describes the interface, not a particular Rust implementation.
    #[doc(hidden)]
    pub fn publish_bound<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: Arc<T>,
        bindings: &ObjectBindings<T>,
    ) -> Option<ObjectLease> {
        let views = bindings.views();
        if !views.contains(&contract) {
            return None;
        }
        self.publish_shared_bound_with(contract, value, &views, Some(bindings.shared()), || {
            crate::call(&OpenObjectSpace {}).flatten()
        })
    }

    fn publish_shared_bound_with<T: Send + Sync + 'static>(
        &self,
        contract: &str,
        value: Arc<T>,
        views: &[&str],
        bindings: Option<Arc<Bindings>>,
        allocate: impl FnOnce() -> Option<i64>,
    ) -> Option<ObjectLease> {
        self.publish_erased_with(contract, value, views, bindings, allocate)
    }

    fn publish_erased_with(
        &self,
        contract: &str,
        value: Arc<dyn Any + Send + Sync>,
        views: &[&str],
        bindings: Option<Arc<Bindings>>,
        allocate: impl FnOnce() -> Option<i64>,
    ) -> Option<ObjectLease> {
        if contract.is_empty() || views.iter().any(|view| view.is_empty()) {
            return None;
        }
        let mut views = std::iter::once(contract)
            .chain(views.iter().copied())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        views.sort_unstable();
        views.dedup();
        self.open(allocate)?;
        let key = identity(&value);
        let mut state = self.0.lock();
        let State::Live(live) = &mut *state else {
            return None;
        };
        // Reserve both IDs before inserting an identity so a failed lease
        // cannot leave behind a stale address or an unowned allocation.
        if live.next == i64::MAX {
            return None;
        }
        let object = if let Some(existing) = live.identities.get(&key) {
            // Different transfers may have different permissions, but an
            // active instance cannot gain a different dispatch implementation.
            match (&existing.bindings, &bindings) {
                (Some(previous), Some(current)) if Arc::ptr_eq(previous, current) => {}
                (None, None) => {}
                _ => return None,
            }
            existing.object
        } else {
            if live.next == i64::MAX - 1 {
                return None;
            }
            let object = live.next_id()?;
            live.identities.insert(
                key,
                Identity {
                    object,
                    leases: 0,
                    bindings: bindings.clone(),
                },
            );
            object
        };
        live.lease(Arc::new(Entry {
            object,
            contract: contract.to_owned(),
            views: views.into(),
            value,
            bindings,
        }))
    }

    /// A separately releasable lease to the same instance and interface.
    pub fn retain(&self, reference: &ObjectLease) -> Option<ObjectLease> {
        let mut state = self.0.lock();
        let State::Live(live) = &mut *state else {
            return None;
        };
        let entry = live.entry(reference)?.clone();
        live.lease(entry)
    }

    /// Acquire an independently releasable view of an existing instance.
    /// The provider, not the caller, declares the allowed closed contracts.
    pub fn retain_view(&self, reference: &ObjectLease, contract: &str) -> Option<ObjectLease> {
        let mut state = self.0.lock();
        let State::Live(live) = &mut *state else {
            return None;
        };
        let entry = live.entry(reference)?.clone();
        if !entry.views.iter().any(|view| view == contract) {
            return None;
        }
        if entry.contract == contract {
            return live.lease(entry);
        }
        live.lease(Arc::new(Entry {
            object: entry.object,
            contract: contract.to_owned(),
            views: entry.views.clone(),
            value: entry.value.clone(),
            bindings: entry.bindings.clone(),
        }))
    }

    /// Match a valid loopback lease to an already owned local allocation.
    /// No new view authority or reference is acquired by comparing identity.
    fn owns(&self, reference: &ObjectLease, value: &Arc<dyn Any + Send + Sync>) -> bool {
        let state = self.0.lock();
        let State::Live(live) = &*state else {
            return false;
        };
        live.entry(reference)
            .is_some_and(|entry| Arc::ptr_eq(&entry.value, value))
    }

    /// Dispatch through a typed local borrow. The lock is released before
    /// calling user code, and the admitted invocation keeps the object alive.
    pub fn with<T: Send + Sync + 'static, R>(
        &self,
        reference: &ObjectLease,
        contract: &str,
        run: impl FnOnce(&T) -> R,
    ) -> Option<R> {
        if contract != reference.contract {
            return None;
        }
        let entry = {
            let state = self.0.lock();
            let State::Live(live) = &*state else {
                return None;
            };
            live.entry(reference)?.clone()
        };
        Some(run(entry.value.downcast_ref::<T>()?))
    }

    /// Select the implementation from the admitted object, not the route.
    /// The entry pins both the instance and its member table through invocation.
    #[cfg(test)]
    fn call_bound<A: 'static, R: 'static>(
        &self,
        reference: &ObjectLease,
        contract: &str,
        signature: &str,
        args: A,
    ) -> Option<R> {
        self.call_bound_with(reference, contract, signature, || Some(args))
    }

    fn call_bound_with<A: 'static, R: 'static>(
        &self,
        reference: &ObjectLease,
        contract: &str,
        signature: &str,
        decode: impl FnOnce() -> Option<A>,
    ) -> Option<R> {
        if contract != reference.contract {
            return None;
        }
        let entry = {
            let state = self.0.lock();
            let State::Live(live) = &*state else {
                return None;
            };
            live.entry(reference)?.clone()
        };
        entry
            .bindings
            .as_ref()?
            .call_with(contract, signature, entry.value.as_ref(), decode)
    }

    /// Releases exactly one lease. Repeated or foreign releases do nothing.
    pub fn release(&self, reference: &ObjectLease) -> bool {
        let removed = {
            let mut state = self.0.lock();
            let State::Live(live) = &mut *state else {
                return false;
            };
            live.remove(reference)
        };
        removed.is_some()
    }

    pub(crate) fn close(&self) {
        let old = std::mem::replace(&mut *self.0.lock(), State::Closed);
        // Destructors can reenter this store; never hold its lock.
        drop(old);
    }
}

/// A member invocation carries the receiver and its typed argument frame.
#[doc(hidden)]
#[derive(yog_data::Schema)]
pub struct ObjectCall<A: yog_data::Schema> {
    pub reference: ObjectLease,
    pub args: A,
}

/// Shared generated handler boundary. A valid nullable reply is encoded as
/// a value, distinct from a stale or wrong-contract receiver (NO_HANDLER).
///
/// # Safety
/// The payload and reply must be valid for the duration of this bus call.
#[doc(hidden)]
pub unsafe fn __yog_serve_object<T, A, R>(
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
    contract: &str,
    run: impl FnOnce(&T, A) -> R,
) -> yog_abi::YogStatus
where
    T: Send + Sync + 'static,
    A: yog_data::Schema,
    R: yog_data::Schema,
{
    unsafe {
        serve_object_call(payload, reply, |reference, args| {
            OBJECTS.with(reference, contract, |object| run(object, args))
        })
    }
}

/// Shared typed route for all implementations of one closed interface slot.
/// The generated route supplies the exact argument/result Schema types.
///
/// # Safety
/// The payload and reply must be valid for the duration of this bus call.
#[doc(hidden)]
pub unsafe fn __yog_serve_bound_object<A, R>(
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
    contract: &str,
    signature: &str,
) -> yog_abi::YogStatus
where
    A: yog_data::Schema + 'static,
    R: yog_data::Schema + 'static,
{
    unsafe {
        __yog_serve_bound_object_with::<ValueArguments<A>, R>(payload, reply, contract, signature)
    }
}

/// Decode transferred arguments only after the actual receiver and slot
/// have been admitted. Local dispatch does not use this codec.
/// # Safety
/// The payload and reply must be valid for the duration of this bus call.
#[doc(hidden)]
pub unsafe fn __yog_serve_bound_object_with<C: ObjectArguments, R: yog_data::Schema + 'static>(
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
    contract: &str,
    signature: &str,
) -> yog_abi::YogStatus {
    unsafe {
        serve_object_call::<C::Wire, R>(payload, reply, |reference, args| {
            OBJECTS.call_bound_with(reference, contract, signature, || C::decode(args))
        })
    }
}

/// Both generated and legacy typed routes use the same decoding, admission,
/// panic containment and nullable-reply semantics.
unsafe fn serve_object_call<A: yog_data::Schema, R: yog_data::Schema>(
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
    run: impl FnOnce(&ObjectLease, A) -> Option<R>,
) -> yog_abi::YogStatus {
    use crate::mods::registry::guard;
    use yog_abi::status;
    use yog_event::Message;
    let Some(call) = ObjectCall::<A>::from_bytes(unsafe { payload.as_slice() }) else {
        return status::BAD_PAYLOAD;
    };
    let Some(answer) = guard(None, || Some(run(&call.reference, call.args))) else {
        return status::FAILED;
    };
    let Some(answer) = answer else {
        return status::NO_HANDLER;
    };
    unsafe { yog_abi::YogReply::send(reply, &answer.to_bytes()) };
    status::OK
}

// One set of transport handlers per exporting generation, not one
// handler per collection or object type. The generator registers these
// before exposing any functions that transfer owned object leases.
unsafe extern "C" fn retain_lease(
    _ud: *mut std::ffi::c_void,
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
) -> yog_abi::YogStatus {
    unsafe {
        crate::__yog_serve(payload, reply, |reference: ObjectLease| {
            OBJECTS.retain(&reference)
        })
    }
}

unsafe extern "C" fn view_lease(
    _ud: *mut std::ffi::c_void,
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
) -> yog_abi::YogStatus {
    unsafe {
        crate::__yog_serve(payload, reply, |call: ObjectCall<String>| {
            OBJECTS.retain_view(&call.reference, &call.args)
        })
    }
}

unsafe extern "C" fn release_lease(
    _ud: *mut std::ffi::c_void,
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
) -> yog_abi::YogStatus {
    unsafe {
        crate::__yog_serve(payload, reply, |reference: ObjectLease| {
            OBJECTS.release(&reference)
        })
    }
}

struct BoundRoute {
    contract: String,
    signature: String,
}

/// One typed handler per Schema pair, reused across all matching slots.
unsafe extern "C" fn serve_bound<C: ObjectArguments, R: yog_data::Schema + 'static>(
    data: *mut std::ffi::c_void,
    payload: yog_abi::YogBytes,
    reply: *const yog_abi::YogReply,
) -> yog_abi::YogStatus {
    let route = unsafe { &*data.cast::<BoundRoute>() };
    unsafe {
        __yog_serve_bound_object_with::<C, R>(payload, reply, &route.contract, &route.signature)
    }
}

impl crate::Registry {
    /// Internal registration of a generated, typed member handler.
    #[doc(hidden)]
    pub fn __provide_object_method(
        &mut self,
        contract: &str,
        signature: &str,
        handler: yog_abi::YogHandlerFn,
    ) -> bool {
        let Some(address) = yog_ids::object_method_address(crate::mod_id(), contract, signature)
        else {
            return false;
        };
        self.provide_raw(&address, handler)
    }

    /// Register the closed, typed slot once, independently of its concrete
    /// implementations. No per-method extern wrapper is needed.
    #[doc(hidden)]
    pub fn __provide_bound_object_method<A, R>(&mut self, contract: &str, signature: &str) -> bool
    where
        A: yog_data::Schema + 'static,
        R: yog_data::Schema + 'static,
    {
        self.__provide_bound_object_method_with::<ValueArguments<A>, R>(contract, signature)
    }

    /// Register the shared route for arguments whose local types differ from their wire shape.
    #[doc(hidden)]
    pub fn __provide_bound_object_method_with<C: ObjectArguments, R: yog_data::Schema + 'static>(
        &mut self,
        contract: &str,
        signature: &str,
    ) -> bool {
        if contract.contains('$') || signature.contains('$') {
            return false;
        }
        let Some(address) = yog_ids::object_method_address(crate::mod_id(), contract, signature)
        else {
            return false;
        };
        // serve_bound reads precisely BoundRoute, pinned by the generation.
        unsafe {
            self.provide_captured(
                &address,
                BoundRoute {
                    contract: contract.to_owned(),
                    signature: signature.to_owned(),
                },
                serve_bound::<C, R>,
            )
        }
    }

    /// Internal registration used once by generated object providers.
    /// A collision fails registration; no existing route is replaced.
    #[doc(hidden)]
    pub fn __provide_object_lifetime(&mut self) -> bool {
        let provider = crate::mod_id();
        if !yog_ids::valid_namespace(provider) {
            return false;
        }
        let retain = yog_ids::join(provider, yog_ids::object_lease::RETAIN);
        let release = yog_ids::join(provider, yog_ids::object_lease::RELEASE);
        let view = yog_ids::join(provider, yog_ids::object_lease::VIEW);
        self.provide_raw(&retain, retain_lease)
            && self.provide_raw(&release, release_lease)
            && self.provide_raw(&view, view_lease)
    }
}

static OBJECTS: ObjectStore = ObjectStore::new();

/// Generated code uses the current library's private object store. The host
/// must admit/drain the enclosing service call before unloading this library.
#[doc(hidden)]
pub fn __object_store() -> &'static ObjectStore {
    &OBJECTS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Arbitrary authored values; the store is unaware of collection types.
    #[derive(Debug, PartialEq, Eq)]
    struct Row {
        name: String,
        coordinates: Vec<(i32, i32)>,
    }

    struct Cursor {
        rows: Mutex<std::vec::IntoIter<Row>>,
        destroyed: Arc<AtomicUsize>,
    }

    impl Drop for Cursor {
        fn drop(&mut self) {
            self.destroyed.fetch_add(1, Ordering::Relaxed);
        }
    }

    const CONTRACT: &str = "System.Collections.IEnumerator\x3cDemo.Row\x3e";

    #[test]
    fn closed_views_preserve_state_identity_and_permission_of_each_transfer() {
        let objects = ObjectStore::new();
        let data = Arc::new(AtomicUsize::new(7));
        let read = objects
            .publish_shared_views_with(
                "Demo.IRead<i32>",
                data.clone(),
                &["Demo.IWrite<i32>"],
                || Some(3),
            )
            .unwrap();
        let restricted = objects
            .publish_shared_with("Demo.IRead<i32>", data.clone(), || panic!("already open"))
            .unwrap();
        assert_eq!(read.object, restricted.object);
        assert!(
            objects
                .retain_view(&restricted, "Demo.IWrite<i32>")
                .is_none()
        );
        assert!(objects.retain_view(&read, "Demo.IWrite<i64>").is_none());
        let write = objects.retain_view(&read, "Demo.IWrite<i32>").unwrap();
        assert_eq!((read.space, read.object), (write.space, write.object));
        assert_ne!(read.lease, write.lease);
        assert!(
            objects
                .with(&read, "Demo.IWrite<i32>", |_: &AtomicUsize| ())
                .is_none()
        );
        objects
            .with(&write, "Demo.IWrite<i32>", |value: &AtomicUsize| {
                value.fetch_add(5, Ordering::SeqCst)
            })
            .unwrap();
        assert!(objects.release(&read));
        assert!(objects.retain_view(&read, "Demo.IWrite<i32>").is_none());
        let restored = objects.retain_view(&write, "Demo.IRead<i32>").unwrap();
        assert_eq!(
            objects.with(&restored, "Demo.IRead<i32>", |value: &AtomicUsize| value
                .load(Ordering::SeqCst)),
            Some(12)
        );
        assert_eq!(
            objects.with(&restricted, "Demo.IRead<i32>", |value: &AtomicUsize| value
                .load(Ordering::SeqCst)),
            Some(12)
        );
        assert!(objects.release(&write));
        assert!(objects.release(&restored));
        assert!(objects.release(&restricted));
        assert_eq!(Arc::strong_count(&data), 1);
    }

    #[test]
    fn one_live_cursor_shared_by_leases_of_an_arbitrary_record() {
        let objects = ObjectStore::new();
        let destroyed = Arc::new(AtomicUsize::new(0));
        let cursor = Cursor {
            rows: Mutex::new(
                vec![
                    Row {
                        name: "first".into(),
                        coordinates: vec![(3, 5)],
                    },
                    Row {
                        name: "second".into(),
                        coordinates: vec![(-1, 0), (2, 4)],
                    },
                ]
                .into_iter(),
            ),
            destroyed: destroyed.clone(),
        };
        let original = objects.publish_with(CONTRACT, cursor, || Some(41)).unwrap();
        let alias = objects.retain(&original).unwrap();
        assert_eq!(alias.object, original.object);
        assert_ne!(alias.lease, original.lease);
        assert_eq!(
            objects
                .with(&alias, CONTRACT, |c: &Cursor| c.rows.lock().next())
                .flatten()
                .unwrap()
                .name,
            "first"
        );
        assert!(objects.release(&alias));
        assert!(!objects.release(&alias));
        assert_eq!(destroyed.load(Ordering::Relaxed), 0);
        assert!(objects.with(&alias, CONTRACT, |_: &Cursor| ()).is_none());
        assert_eq!(
            objects
                .with(&original, CONTRACT, |c: &Cursor| c.rows.lock().next())
                .flatten()
                .unwrap()
                .coordinates,
            vec![(-1, 0), (2, 4)]
        );
        assert_eq!(
            objects.with(&original, CONTRACT, |c: &Cursor| c.rows.lock().next()),
            Some(None)
        );
        assert!(objects.release(&original));
        assert_eq!(destroyed.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn one_instance_has_one_identity_across_closed_contracts() {
        let objects = ObjectStore::new();
        let value = Arc::new(AtomicUsize::new(0));
        let a = objects
            .publish_shared_with("Demo.IRead", value.clone(), || Some(3))
            .unwrap();
        let b = objects
            .publish_shared_with("Demo.IWrite", value.clone(), || panic!("already open"))
            .unwrap();
        let c = objects
            .publish_shared_with("Demo.IRead", value.clone(), || panic!("already open"))
            .unwrap();
        assert_eq!(a.object, b.object);
        assert_eq!(a.object, c.object);
        assert_ne!(a.lease, b.lease);
        assert_ne!(a.lease, c.lease);
        assert_eq!(
            objects.with(&b, "Demo.IWrite", |n: &AtomicUsize| n
                .fetch_add(7, Ordering::Relaxed)),
            Some(0)
        );
        assert_eq!(
            objects.with(&a, "Demo.IRead", |n: &AtomicUsize| n
                .load(Ordering::Relaxed)),
            Some(7)
        );
        let forged = ObjectLease {
            contract: b.contract.clone(),
            ..a.clone()
        };
        assert!(objects.retain(&forged).is_none());
        let equal_but_distinct = objects
            .publish_with("Demo.IRead", AtomicUsize::new(7), || panic!("already open"))
            .unwrap();
        assert_ne!(equal_but_distinct.object, a.object);
        assert!(objects.release(&a));
        assert!(objects.release(&b));
        assert!(objects.release(&c));
        assert!(objects.release(&equal_but_distinct));
        {
            let State::Live(live) = &*objects.0.lock() else {
                panic!("closed")
            };
            assert!(live.identities.is_empty());
        }
        let fresh = objects
            .publish_shared_with("Demo.IRead", value, || panic!("already open"))
            .unwrap();
        assert_ne!(fresh.object, a.object);
        assert!(objects.retain(&a).is_none());
        assert_eq!(
            objects.with(&fresh, "Demo.IRead", |n: &AtomicUsize| n
                .load(Ordering::Relaxed)),
            Some(7)
        );
        assert!(objects.release(&fresh));
    }

    #[test]
    fn a_foreign_generation_or_contract_never_resolves() {
        let old = ObjectStore::new();
        let current = ObjectStore::new();
        let reference = old.publish_with("Demo.Counter", 5_i32, || Some(6)).unwrap();
        let new = current
            .publish_with("Demo.Counter", 7_i32, || Some(7))
            .unwrap();
        assert_eq!(reference.object, new.object);
        assert_eq!(reference.lease, new.lease);
        for fake in [
            reference,
            ObjectLease {
                object: new.object + 1,
                ..new.clone()
            },
            ObjectLease {
                lease: new.lease + 1,
                ..new.clone()
            },
            ObjectLease {
                contract: "Demo.Other".into(),
                ..new.clone()
            },
        ] {
            assert!(current.retain(&fake).is_none());
            assert!(current.with(&fake, "Demo.Counter", |_: &i32| ()).is_none());
            assert!(!current.release(&fake));
        }
        assert!(current.with(&new, "Demo.Other", |_: &i32| ()).is_none());
        assert!(current.with(&new, "Demo.Counter", |_: &i64| ()).is_none());
        assert_eq!(current.with(&new, "Demo.Counter", |n: &i32| *n), Some(7));
    }

    #[test]
    fn retirement_rejects_new_calls_without_invalidating_an_admitted_borrow() {
        let objects = ObjectStore::new();
        let reference = objects
            .publish_with("Demo.Counter", 7_i32, || Some(9))
            .unwrap();
        assert_eq!(
            objects.with(&reference, "Demo.Counter", |n: &i32| {
                objects.close();
                assert!(
                    objects
                        .with(&reference, "Demo.Counter", |_: &i32| ())
                        .is_none()
                );
                assert!(
                    objects
                        .publish_with("Demo.Counter", 8_i32, || panic!("closed"))
                        .is_none()
                );
                *n
            }),
            Some(7)
        );
        assert!(!objects.release(&reference));
        assert!(objects.retain(&reference).is_none());
    }

    #[test]
    fn concurrent_retain_and_dispatch_share_one_state_without_reusing_leases() {
        let objects = ObjectStore::new();
        let base = objects
            .publish_with("Demo.Counter", AtomicUsize::new(0), || Some(1))
            .unwrap();
        let issued = Mutex::new(std::collections::HashSet::new());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let objects = &objects;
                let base = &base;
                let issued = &issued;
                scope.spawn(move || {
                    for _ in 0..256 {
                        let lease = objects.retain(base).unwrap();
                        assert!(issued.lock().insert(lease.lease));
                        assert_eq!(lease.object, base.object);
                        objects
                            .with(&lease, "Demo.Counter", |n: &AtomicUsize| {
                                n.fetch_add(1, Ordering::Relaxed);
                            })
                            .unwrap();
                        assert!(objects.release(&lease));
                        assert!(!objects.release(&lease));
                    }
                });
            }
        });
        assert_eq!(issued.lock().len(), 2048);
        assert_eq!(
            objects.with(&base, "Demo.Counter", |n: &AtomicUsize| n
                .load(Ordering::Relaxed)),
            Some(2048)
        );
        assert!(objects.release(&base));
    }

    #[test]
    fn user_drop_can_reenter_after_release_and_close() {
        struct Reenter(Arc<ObjectStore>, Arc<AtomicUsize>);
        impl Drop for Reenter {
            fn drop(&mut self) {
                self.0.close();
                self.1.fetch_add(1, Ordering::Relaxed);
            }
        }
        let objects = Arc::new(ObjectStore::new());
        let dropped = Arc::new(AtomicUsize::new(0));
        let a = objects
            .publish_with(
                "Demo.Reenter",
                Reenter(objects.clone(), dropped.clone()),
                || Some(1),
            )
            .unwrap();
        objects
            .publish_with(
                "Demo.Reenter",
                Reenter(objects.clone(), dropped.clone()),
                || panic!("already open"),
            )
            .unwrap();
        assert!(objects.release(&a));
        assert_eq!(dropped.load(Ordering::Relaxed), 2);
    }
}
