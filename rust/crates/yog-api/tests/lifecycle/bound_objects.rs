//! Exercise one registered contract against distinct implementations, using
//! actual SDK requests, replies and remote lifetime routes.

use super::*;

pub(super) fn register(registry: &mut Registry) {
    assert!(registry.__provide_bound_object_method::<i64, Option<i64>>(COUNTER, CHANGE));
    assert!(registry.__provide_bound_object_method::<(), i64>(READER, READ));
    assert!(registry.__provide_bound_object_method::<i64, Option<i64>>(COMBINED, CHANGE));
    assert!(registry.__provide_bound_object_method::<i64, Option<i64>>(COMBINED, OTHER_CHANGE));
    assert!(!registry.__provide_bound_object_method::<i64, Option<i64>>(COUNTER, CHANGE));
    assert!(!registry.__provide_bound_object_method::<(), i64>("Test.IFoo<$0>", READ));
}

const COUNTER: &str = "Test.ICounter";
const READER: &str = "Test.IReader";
const COMBINED: &str = "Test.ICombined";
const OTHER_CHANGE: &str = "Test.IOtherCounter::Add(i64):i64?";
const CHANGE: &str = "Test.ICounter::Add(i64):i64?";
const READ: &str = "Test.IReader::get:Value():i64";

struct Counter(AtomicUsize);
impl Counter {
    fn add(&self, n: i64) -> Option<i64> {
        if n == -2 {
            panic!("intentional bound method failure");
        }
        if n < 0 {
            return None;
        }
        Some((self.0.fetch_add(n as usize, Ordering::SeqCst) + n as usize) as i64)
    }
}
// A normal exported factory transfers an existing instance. The caller
// never constructs or passes an ObjectLease itself.
struct Factory {
    instance: std::sync::Arc<Counter>,
    bindings: yog_api::ObjectBindings<Counter>,
}

fn factory() -> &'static Factory {
    static FACTORY: std::sync::OnceLock<Factory> = std::sync::OnceLock::new();
    FACTORY.get_or_init(|| {
        let mut bindings = yog_api::ObjectBindings::<Counter>::default();
        assert!(bindings.view(COUNTER));
        assert!(bindings.view(READER));
        assert!(bindings.bind(COUNTER, CHANGE, Counter::add));
        assert!(bindings.bind(READER, READ, |o, ()| o.0.load(Ordering::SeqCst) as i64));
        Factory {
            instance: std::sync::Arc::new(Counter(AtomicUsize::new(0))),
            bindings,
        }
    })
}

static FACTORY_CALLS: AtomicUsize = AtomicUsize::new(0);
static REPLAY: Mutex<Option<yog_api::ObjectLease>> = Mutex::new(None);

#[yog_api::yog_export]
pub fn acquire_counter(reader: bool) -> yog_api::ObjectLease {
    FACTORY_CALLS.fetch_add(1, Ordering::SeqCst);
    let factory = factory();
    yog_api::__object_store()
        .publish_bound(
            if reader { READER } else { COUNTER },
            factory.instance.clone(),
            &factory.bindings,
        )
        .unwrap()
}

#[yog_api::yog_export]
pub fn find_counter(present: bool) -> Option<yog_api::ObjectLease> {
    present.then(|| acquire_counter(false))
}

#[yog_api::yog_export]
pub fn replay_counter() -> yog_api::ObjectLease {
    REPLAY.lock().unwrap().clone().unwrap()
}

pub(super) fn exercise_factory() {
    use std::sync::Arc;
    use yog_api::RemoteObject;

    assert_eq!(Arc::strong_count(&factory().instance), 1);
    let start = FACTORY_CALLS.load(Ordering::SeqCst);
    assert!(
        RemoteObject::receive_export("test:other", "acquire_counter", COUNTER, &false).is_none()
    );
    assert!(
        RemoteObject::receive_export("test", "acquire_counter", "Test.I<$0>", &false).is_none()
    );
    assert!(RemoteObject::receive_export("test", "acquire_counter", "", &false).is_none());
    assert_eq!(FACTORY_CALLS.load(Ordering::SeqCst), start);
    assert!(RemoteObject::receive_export("other", "acquire_counter", COUNTER, &false).is_none());
    assert!(RemoteObject::receive_optional_export("test", "not_found", COUNTER, &true).is_none());
    assert!(matches!(
        RemoteObject::receive_optional_export("test", "find_counter", COUNTER, &false),
        Some(None)
    ));
    // A provider that returns the wrong view after allocating a lease must
    // have that lease released, without accidentally retaining another view.
    assert!(RemoteObject::receive_export("test", "acquire_counter", COUNTER, &true).is_none());
    assert!(RemoteObject::receive_optional_export("test", "find_counter", READER, &true).is_none());
    assert_eq!(Arc::strong_count(&factory().instance), 1);

    let a = RemoteObject::receive_export("test", "acquire_counter", COUNTER, &false).unwrap();
    let b = RemoteObject::receive_optional_export("test", "find_counter", COUNTER, &true)
        .unwrap()
        .unwrap();
    assert!(a.same_instance(&b));
    assert_ne!(a.reference().unwrap().lease, b.reference().unwrap().lease);
    assert_eq!(
        a.call_method::<_, Option<i64>>(COUNTER, CHANGE, 5_i64),
        Some(Some(5))
    );
    assert_eq!(b.call_method::<_, i64>(READER, READ, ()), Some(5));
    assert_eq!(Arc::strong_count(&factory().instance), 4);

    // Reject a repeated exact lease with an incompatible requested result.
    // Rejecting it must not close the live owner of the previous transfer.
    *REPLAY.lock().unwrap() = Some(a.reference().unwrap().clone());
    assert!(RemoteObject::receive_export("test", "replay_counter", READER, &()).is_none());
    assert_eq!(
        a.call_method::<_, Option<i64>>(COUNTER, CHANGE, 2_i64),
        Some(Some(7))
    );
    *REPLAY.lock().unwrap() = None;

    drop(a);
    assert_eq!(b.call_method::<_, i64>(READER, READ, ()), Some(7));
    drop(b);
    assert_eq!(Arc::strong_count(&factory().instance), 1);
}

// This class is Send, but not Sync: the generated instance cell owns the lock.
struct OtherCounter(std::cell::Cell<i64>);

pub(super) fn exercise() {
    use std::sync::Arc;
    use yog_api::{ObjectBindings, ObjectCell, RemoteObject, RemoteObjectLease};
    let store = yog_api::__object_store();

    let mut bindings = ObjectBindings::<Counter>::default();
    assert!(bindings.view(COUNTER));
    assert!(bindings.view(READER));
    assert!(bindings.view(COMBINED));
    assert!(bindings.view("Test.IMarker"));
    assert!(!bindings.view(COUNTER));
    assert!(!bindings.view("Test.IReader<$0>"));
    assert!(bindings.bind(COUNTER, CHANGE, Counter::add));
    assert!(!bindings.bind(COUNTER, CHANGE, |_, _: i64| Some(99_i64)));
    assert!(bindings.bind(READER, READ, |o, ()| o.0.load(Ordering::SeqCst) as i64));
    // Two inherited slots have identical short signatures, but different
    // declaring interfaces. Both must dispatch correctly on one receiver.
    assert!(bindings.bind(COMBINED, CHANGE, Counter::add));
    assert!(bindings.bind(COMBINED, OTHER_CHANGE, |o, n: i64| {
        Some(o.0.load(Ordering::SeqCst) as i64 - n)
    }));
    let instance = Arc::new(Counter(AtomicUsize::new(1)));
    assert!(
        store
            .publish_bound("Test.Unknown", instance.clone(), &bindings)
            .is_none()
    );
    let first = store
        .publish_bound(COUNTER, instance.clone(), &bindings)
        .unwrap();
    let repeated = store
        .publish_bound(READER, instance.clone(), &bindings)
        .unwrap();
    assert_eq!(first.object, repeated.object);
    assert!(!bindings.view("Test.INew"));
    let mut conflicting = ObjectBindings::<Counter>::default();
    assert!(conflicting.view(COUNTER));
    assert!(
        store
            .publish_bound(COUNTER, instance.clone(), &conflicting)
            .is_none()
    );

    let mut other = ObjectBindings::<ObjectCell<OtherCounter>>::default();
    assert!(other.view(COUNTER));
    assert!(other.view(READER));
    assert!(other.bind_mut(COUNTER, CHANGE, |o, n: i64| {
        if n == -2 {
            panic!("intentional mutable object failure");
        }
        if n < 0 {
            return None;
        }
        let v = o.0.get_mut();
        *v += n * 2;
        Some(*v)
    }));
    assert!(other.bind_mut(READER, READ, |o, ()| o.0.get()));
    let second = store
        .publish_bound(
            COUNTER,
            Arc::new(ObjectCell::new(OtherCounter(std::cell::Cell::new(10)))),
            &other,
        )
        .unwrap();
    assert_ne!(first.object, second.object);

    let a = RemoteObjectLease::adopt_provider("test", first).unwrap();
    let b = RemoteObjectLease::adopt_provider("test", second).unwrap();
    let reader = a.retain_view("test", READER).unwrap();
    let marker = a.retain_view("test", "Test.IMarker").unwrap();
    let combined = a.retain_view("test", COMBINED).unwrap();
    let other_reader = b.retain_view("test", READER).unwrap();
    assert_eq!(
        a.call_method::<_, Option<i64>>("test", CHANGE, 3_i64),
        Some(Some(4))
    );
    assert_eq!(
        b.call_method::<_, Option<i64>>("test", CHANGE, 3_i64),
        Some(Some(16))
    );
    assert_eq!(
        a.call_method::<_, Option<i64>>("test", CHANGE, -1_i64),
        Some(None)
    );
    assert_eq!(reader.call_method::<_, i64>("test", READ, ()), Some(4));
    assert_eq!(
        combined.call_method::<_, Option<i64>>("test", CHANGE, 3_i64),
        Some(Some(7))
    );
    assert_eq!(
        combined.call_method::<_, Option<i64>>("test", OTHER_CHANGE, 3_i64),
        Some(Some(4))
    );
    assert_eq!(
        other_reader.call_method::<_, i64>("test", READ, ()),
        Some(16)
    );
    assert!(b.retain_view("test", "Test.IMarker").is_none());
    assert_eq!(
        reader.call_method::<_, Option<i64>>("test", CHANGE, 3_i64),
        None
    );

    let reference = a.reference().unwrap().clone();
    let wrong = yog_api::ObjectCall {
        reference: reference.clone(),
        args: 1_i64,
    }
    .to_bytes();
    let mut reply = Vec::new();
    assert_eq!(
        unsafe {
            yog_api::__yog_serve_bound_object::<i64, i64>(
                YogBytes::new(&wrong),
                &YogReply::to_vec(&mut reply),
                COUNTER,
                CHANGE,
            )
        },
        status::NO_HANDLER
    );
    assert_eq!(
        unsafe {
            yog_api::__yog_serve_bound_object::<i64, Option<i64>>(
                YogBytes::new(&wrong),
                &YogReply::to_vec(&mut reply),
                READER,
                CHANGE,
            )
        },
        status::NO_HANDLER
    );
    a.close();
    assert_eq!(reader.call_method::<_, i64>("test", READ, ()), Some(7));
    let again = marker.retain_view("test", COUNTER).unwrap();
    assert_eq!(
        again.call_method::<_, Option<i64>>("test", CHANGE, 2_i64),
        Some(Some(9))
    );
    assert_eq!(reader.call_method::<_, i64>("test", READ, ()), Some(9));
    assert_eq!(instance.0.load(Ordering::SeqCst), 9);
    // A panic and concurrent calls do not invalidate another interface view
    // or hold the table/instance store lock during user code.
    assert_eq!(
        again.call_method::<_, Option<i64>>("test", CHANGE, -2_i64),
        None
    );
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..64 {
                    assert!(
                        again
                            .call_method::<_, Option<i64>>("test", CHANGE, 1_i64)
                            .flatten()
                            .is_some()
                    );
                }
            });
        }
    });
    assert_eq!(reader.call_method::<_, i64>("test", READ, ()), Some(265));
    assert_eq!(
        other_reader.call_method::<_, i64>("test", READ, ()),
        Some(16)
    );
    // The mutable concrete class shares its state through both views and
    // does not require the authored implementation to contain its own lock.
    assert_eq!(
        b.call_method::<_, Option<i64>>("test", CHANGE, -1_i64),
        Some(None)
    );
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..64 {
                    assert!(
                        b.call_method::<_, Option<i64>>("test", CHANGE, 1_i64)
                            .flatten()
                            .is_some()
                    );
                }
            });
        }
    });
    assert_eq!(
        other_reader.call_method::<_, i64>("test", READ, ()),
        Some(528)
    );
    assert_eq!(
        b.call_method::<_, Option<i64>>("test", CHANGE, -2_i64),
        None
    );
    // A poisoned mutable class fails closed across all its views. A distinct
    // live instance using the same route continues to work normally.
    assert_eq!(other_reader.call_method::<_, i64>("test", READ, ()), None);
    assert_eq!(reader.call_method::<_, i64>("test", READ, ()), Some(265));
    assert!(store.release(&repeated));
    again.close();
    marker.close();
    combined.close();
    reader.close();
    b.close();
    other_reader.close();
    // Generated consumer proxies retain receiver views lazily on one owner,
    // share those references across aliases, and compare identity independently
    // of the contract or lease that originally transferred the object.
    assert_eq!(Arc::strong_count(&instance), 1);
    let primary = RemoteObject::adopt(
        "test",
        store
            .publish_bound(COUNTER, instance.clone(), &bindings)
            .unwrap(),
    )
    .unwrap();
    let secondary = RemoteObject::adopt(
        "test",
        store
            .publish_bound(READER, instance.clone(), &bindings)
            .unwrap(),
    )
    .unwrap();
    let distinct = RemoteObject::adopt(
        "test",
        store
            .publish_bound(COUNTER, Arc::new(Counter(AtomicUsize::new(0))), &bindings)
            .unwrap(),
    )
    .unwrap();
    assert!(primary.same_instance(&secondary));
    assert!(!primary.same_instance(&distinct));
    assert_ne!(
        primary.reference().unwrap().lease,
        secondary.reference().unwrap().lease
    );
    assert!(!primary.supports_view("Test.Unknown"));
    let alias = primary.clone();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..64 {
                    assert!(alias.supports_view(COMBINED));
                    assert!(
                        alias
                            .call_method::<_, Option<i64>>(COMBINED, CHANGE, 1_i64)
                            .flatten()
                            .is_some()
                    );
                }
            });
        }
    });
    assert!(alias.supports_view("Test.IMarker"));
    assert!(alias.supports_view(READER));
    // Two root transfers, three cached views, and the original local owner.
    // Racing casts must release all redundant leases before returning.
    assert_eq!(Arc::strong_count(&instance), 6);
    assert_eq!(alias.call_method::<_, i64>(READER, READ, ()), Some(521));
    assert_eq!(secondary.call_method::<_, i64>(READER, READ, ()), Some(521));
    assert_eq!(
        alias.call_method::<_, Option<i64>>(COMBINED, OTHER_CHANGE, 1_i64),
        Some(Some(520))
    );
    assert_eq!(
        alias.call_method::<_, Option<i64>>(COMBINED, CHANGE, -1_i64),
        Some(None)
    );
    assert_eq!(
        alias.call_method::<_, Option<i64>>(READER, CHANGE, 1_i64),
        None
    );
    drop(primary);
    assert_eq!(alias.call_method::<_, i64>(READER, READ, ()), Some(521));
    drop((alias, secondary, distinct));
    assert_eq!(Arc::strong_count(&instance), 1);
    assert!(bindings.view("Test.INew"));

    // Equality is not authority: two transfers of the same instance may
    // have different view permissions. Their caches must stay independent.
    let restricted_instance = Arc::new(0u8);
    let limited = RemoteObject::adopt(
        "test",
        store
            .publish_shared_views("Test.IRead", restricted_instance.clone(), &[])
            .unwrap(),
    )
    .unwrap();
    let broad = RemoteObject::adopt(
        "test",
        store
            .publish_shared_views("Test.IRead", restricted_instance.clone(), &["Test.IWrite"])
            .unwrap(),
    )
    .unwrap();
    assert!(limited.same_instance(&broad));
    assert!(broad.supports_view("Test.IWrite"));
    assert!(!limited.supports_view("Test.IWrite"));
    assert_eq!(Arc::strong_count(&restricted_instance), 4);
    drop((limited, broad));
    assert_eq!(Arc::strong_count(&restricted_instance), 1);
}
