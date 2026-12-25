mod support;

use std::{
    marker::PhantomData,
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering},
};
use support::{Gate, WakeCount, poll, ready, run};
use yog_di::{Arc, ContainerBuilder, Error, Lifetime, ServiceKey};

trait Clock: Send + Sync {
    fn ticks(&self) -> u32;
}

struct Fixed(u32);
impl Clock for Fixed {
    fn ticks(&self) -> u32 {
        self.0
    }
}

struct Key<T>(PhantomData<T>);
struct Absent;
struct Failing;
struct Async;
struct SyncKey;

#[test]
fn optional_resolution_distinguishes_absence_from_activation_failure() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<dyn Clock, _, _>(Lifetime::Scoped, (), {
            let calls = calls.clone();
            move |()| {
                calls.fetch_add(1, Ordering::SeqCst);
                Arc::new(Fixed(7))
            }
        })
        .unwrap();
    builder
        .keyed_instance::<dyn Clock, Key<Key<SyncKey>>>(Arc::new(Fixed(9)))
        .unwrap();
    let failure = Error::MissingService {
        service: ServiceKey::keyed::<dyn Clock, Failing>(),
        required_by: None,
    };
    builder
        .try_register_keyed::<dyn Clock, Failing, _, _>(Lifetime::Singleton, (), {
            let failure = failure.clone();
            move |()| Err(failure.clone())
        })
        .unwrap();
    let root = builder.build().unwrap();
    let mut scope = root.scope();
    assert!(scope.try_resolve::<Absent>().unwrap().is_none());
    assert!(
        scope
            .try_resolve_keyed::<dyn Clock, Absent>()
            .unwrap()
            .is_none()
    );
    assert!(run(scope.try_resolve_async::<Absent>()).unwrap().is_none());
    assert!(
        run(scope.try_resolve_keyed_async::<dyn Clock, Absent>())
            .unwrap()
            .is_none()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let value = scope.try_resolve::<dyn Clock>().unwrap().unwrap();
    assert_eq!(value.ticks(), 7);
    assert!(Arc::ptr_eq(&value, &scope.resolve::<dyn Clock>().unwrap()));
    assert!(Arc::ptr_eq(
        &value,
        &run(scope.try_resolve_async::<dyn Clock>())
            .unwrap()
            .unwrap()
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let keyed = scope
        .try_resolve_keyed::<dyn Clock, Key<Key<SyncKey>>>()
        .unwrap()
        .unwrap();
    assert_eq!(keyed.ticks(), 9);
    assert!(Arc::ptr_eq(
        &keyed,
        &run(scope.try_resolve_keyed_async::<dyn Clock, Key<Key<SyncKey>>>())
            .unwrap()
            .unwrap()
    ));
    assert_eq!(
        scope.try_resolve_keyed::<dyn Clock, Failing>().err(),
        Some(failure.clone())
    );
    assert_eq!(
        run(scope.try_resolve_keyed_async::<dyn Clock, Failing>()).err(),
        Some(failure)
    );
    run(scope.dispose_async()).unwrap();
    assert_eq!(
        scope.try_resolve::<Absent>().err(),
        Some(Error::ScopeDisposed)
    );
    assert_eq!(
        run(scope.try_resolve_async::<Absent>()).err(),
        Some(Error::ScopeDisposed)
    );
}

#[test]
fn optional_async_shares_pending_slot_and_retries_cancelled_owner() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register_keyed_async::<dyn Clock, Async, _, _, _>(Lifetime::Singleton, (), {
            let gate = gate.clone();
            let calls = calls.clone();
            move |()| {
                let gate = gate.clone();
                let calls = calls.clone();
                async move {
                    let value = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    gate.wait().await;
                    Arc::new(Fixed(value as u32)) as Arc<dyn Clock>
                }
            }
        })
        .unwrap();
    let root = builder.build().unwrap();
    let one = root.scope();
    let two = root.scope();
    assert_eq!(
        one.try_resolve_keyed::<dyn Clock, Async>().err(),
        Some(Error::AsyncActivationRequired(ServiceKey::keyed::<
            dyn Clock,
            Async,
        >()))
    );
    let wake = Arc::new(WakeCount::default());
    let mut owner = Box::pin(one.try_resolve_keyed_async::<dyn Clock, Async>());
    let mut follower = pin!(two.resolve_keyed_async::<dyn Clock, Async>());
    assert!(poll(owner.as_mut(), &wake).is_pending());
    assert!(poll(follower.as_mut(), &wake).is_pending());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    drop(owner);
    assert!(poll(follower.as_mut(), &wake).is_pending());
    gate.open();
    let value = ready(poll(follower.as_mut(), &wake));
    assert_eq!(value.ticks(), 2);
    let optional = run(one.try_resolve_keyed_async::<dyn Clock, Async>())
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&value, &optional));
}
