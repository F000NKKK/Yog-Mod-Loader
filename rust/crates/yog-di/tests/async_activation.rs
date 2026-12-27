mod support;
use std::{
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering},
    task::Poll,
    thread,
    time::Duration,
};
use support::{Gate, WakeCount, poll, ready, run};

use yog_di::{Arc, ContainerBuilder, Error, Lifetime, ServiceKey, dependency};

struct Service(usize);
struct Consumer(Arc<Service>);

#[test]
fn async_dependency_propagates_through_sync_factory_and_singleton_is_shared() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<Service, _, _, _>(Lifetime::Singleton, (), {
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            move |()| {
                let gate = Arc::clone(&gate);
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    gate.wait().await;
                    Arc::new(Service(42))
                }
            }
        })
        .unwrap();
    builder
        .register::<Consumer, _, _>(Lifetime::Scoped, dependency::<Service>(), |service| {
            Arc::new(Consumer(service))
        })
        .unwrap();

    let container = builder.build().unwrap();
    let first = container.scope();
    let second = container.scope();
    assert_eq!(
        first.resolve::<Consumer>().err(),
        Some(Error::AsyncActivationRequired(ServiceKey::of::<Consumer>()))
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let first_wake = Arc::new(WakeCount::default());
    let second_wake = Arc::new(WakeCount::default());
    let mut one = pin!(first.resolve_async::<Consumer>());
    let mut two = pin!(second.resolve_async::<Consumer>());
    assert!(poll(one.as_mut(), &first_wake).is_pending());
    assert!(poll(two.as_mut(), &second_wake).is_pending());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(second_wake.0.load(Ordering::SeqCst), 0);
    gate.open();
    assert_eq!(first_wake.0.load(Ordering::SeqCst), 1);
    let one = ready(poll(one.as_mut(), &first_wake));
    assert_eq!(second_wake.0.load(Ordering::SeqCst), 1);
    let two = ready(poll(two.as_mut(), &second_wake));
    assert!(!Arc::ptr_eq(&one, &two));
    assert!(Arc::ptr_eq(&one.0, &two.0));
    assert_eq!(one.0.0, 42);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn cancelling_owner_releases_slot_and_dropped_waiter_is_not_woken() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<Service, _, _, _>(Lifetime::Scoped, (), {
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            move |()| {
                let gate = Arc::clone(&gate);
                let calls = Arc::clone(&calls);
                async move {
                    let value = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    gate.wait().await;
                    Arc::new(Service(value))
                }
            }
        })
        .unwrap();
    let scope = builder.build().unwrap().scope();
    let owner_wake = Arc::new(WakeCount::default());
    let cancelled_wake = Arc::new(WakeCount::default());
    let surviving_wake = Arc::new(WakeCount::default());
    let mut owner = Box::pin(scope.resolve_async::<Service>());
    let mut cancelled = Box::pin(scope.resolve_async::<Service>());
    let mut survivor = Box::pin(scope.resolve_async::<Service>());
    assert!(poll(owner.as_mut(), &owner_wake).is_pending());
    assert!(poll(cancelled.as_mut(), &cancelled_wake).is_pending());
    assert!(poll(survivor.as_mut(), &surviving_wake).is_pending());
    drop(cancelled);
    drop(owner);
    assert_eq!(cancelled_wake.0.load(Ordering::SeqCst), 0);
    assert_eq!(surviving_wake.0.load(Ordering::SeqCst), 1);
    assert!(poll(survivor.as_mut(), &surviving_wake).is_pending());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    gate.open();
    let activated = ready(poll(survivor.as_mut(), &surviving_wake));
    assert_eq!(activated.0, 2);
    let cached = ready(poll(
        pin!(scope.resolve_async::<Service>()).as_mut(),
        &surviving_wake,
    ));
    assert!(Arc::ptr_eq(&activated, &cached));
}

#[test]
fn fallible_async_activation_can_retry_and_does_not_cache_failure() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .try_register_async::<Service, _, _, _>(Lifetime::Singleton, (), {
            let attempts = Arc::clone(&attempts);
            move |()| {
                let attempts = Arc::clone(&attempts);
                async move {
                    if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                        Err(Error::factory::<Service>("retry"))
                    } else {
                        Ok(Arc::new(Service(7)))
                    }
                }
            }
        })
        .unwrap();
    let scope = builder.build().unwrap().scope();
    let wake = Arc::new(WakeCount::default());
    assert!(matches!(
        poll(pin!(scope.resolve_async::<Service>()).as_mut(), &wake),
        Poll::Ready(Err(Error::Factory { .. }))
    ));
    let one = ready(poll(pin!(scope.resolve_async::<Service>()).as_mut(), &wake));
    let two = ready(poll(pin!(scope.resolve_async::<Service>()).as_mut(), &wake));
    assert_eq!(one.0, 7);
    assert!(Arc::ptr_eq(&one, &two));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[test]
fn concurrent_async_resolvers_share_one_activation_across_threads() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<Service, _, _, _>(Lifetime::Singleton, (), {
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            move |()| {
                let gate = Arc::clone(&gate);
                let calls = Arc::clone(&calls);
                let started_tx = started_tx.clone();
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    started_tx.send(()).unwrap();
                    gate.wait().await;
                    Arc::new(Service(9))
                }
            }
        })
        .unwrap();
    let root = builder.build().unwrap();
    thread::scope(|threads| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let scope = root.scope();
                threads.spawn(move || run(scope.resolve_async::<Service>()).unwrap())
            })
            .collect();
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        gate.open();
        let values: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert!(values.iter().all(|value| Arc::ptr_eq(value, &values[0])));
        assert_eq!(values[0].0, 9);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn asynchronous_scoped_and_transient_lifetimes_remain_distinct() {
    struct Transient;
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<Service, _, _, _>(Lifetime::Scoped, (), |()| async {
            Arc::new(Service(1))
        })
        .unwrap();
    builder
        .register_async::<Transient, _, _, _>(Lifetime::Transient, (), |()| async {
            Arc::new(Transient)
        })
        .unwrap();
    let root = builder.build().unwrap();
    let a = root.scope();
    let b = root.scope();
    let first = run(a.resolve_async::<Service>()).unwrap();
    assert!(Arc::ptr_eq(
        &first,
        &run(a.resolve_async::<Service>()).unwrap()
    ));
    assert!(!Arc::ptr_eq(
        &first,
        &run(b.resolve_async::<Service>()).unwrap()
    ));
    assert!(!Arc::ptr_eq(
        &run(a.resolve_async::<Transient>()).unwrap(),
        &run(a.resolve_async::<Transient>()).unwrap()
    ));
}

#[test]
fn async_captive_dependencies_are_rejected_before_activation() {
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<Service, _, _, _>(Lifetime::Scoped, (), |()| async {
            panic!("factory must not run");
        })
        .unwrap();
    builder
        .register::<Consumer, _, _>(Lifetime::Singleton, dependency::<Service>(), |service| {
            Arc::new(Consumer(service))
        })
        .unwrap();
    assert!(matches!(builder.build(), Err(Error::CaptiveDependency(_))));
}

#[test]
fn cancelled_waiter_slots_are_reused_without_waking_old_registrations() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<Service, _, _, _>(Lifetime::Singleton, (), {
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            move |()| {
                let gate = Arc::clone(&gate);
                let calls = Arc::clone(&calls);
                async move {
                    let value = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    gate.wait().await;
                    Arc::new(Service(value))
                }
            }
        })
        .unwrap();
    let scope = builder.build().unwrap().scope();
    let owner_wake = Arc::new(WakeCount::default());
    let mut owner = Box::pin(scope.resolve_async::<Service>());
    assert!(poll(owner.as_mut(), &owner_wake).is_pending());
    let wakes: Vec<_> = (0..256).map(|_| Arc::new(WakeCount::default())).collect();
    let mut waiters: Vec<_> = wakes
        .iter()
        .map(|wake| {
            let mut future = Box::pin(scope.resolve_async::<Service>());
            assert!(poll(future.as_mut(), wake).is_pending());
            Some(future)
        })
        .collect();
    for index in (0..256).step_by(2) {
        drop(waiters[index].take());
    }
    let replacements: Vec<_> = (0..128).map(|_| Arc::new(WakeCount::default())).collect();
    let mut new_waiters: Vec<_> = replacements
        .iter()
        .map(|wake| {
            let mut future = Box::pin(scope.resolve_async::<Service>());
            assert!(poll(future.as_mut(), wake).is_pending());
            future
        })
        .collect();
    gate.open();
    let result = ready(poll(owner.as_mut(), &owner_wake));
    for (index, wake) in wakes.iter().enumerate() {
        assert_eq!(wake.0.load(Ordering::SeqCst), index % 2);
        if let Some(waiter) = &mut waiters[index] {
            assert!(Arc::ptr_eq(&result, &ready(poll(waiter.as_mut(), wake))));
        }
    }
    for (waiter, wake) in new_waiters.iter_mut().zip(&replacements) {
        assert_eq!(wake.0.load(Ordering::SeqCst), 1);
        assert!(Arc::ptr_eq(&result, &ready(poll(waiter.as_mut(), wake))));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn nested_typed_async_inputs_preserve_order_and_retry_after_cancel() {
    use std::sync::Mutex;
    use yog_di::keyed_dependency;
    struct First;
    struct Second;
    struct Key;
    struct Last;
    struct Combined;
    let trace = Arc::new(Mutex::new(Vec::new()));
    let gate = Arc::new(Gate::default());
    let mut builder = ContainerBuilder::new();
    builder
        .register::<First, _, _>(Lifetime::Scoped, (), {
            let trace = trace.clone();
            move |()| {
                trace.lock().unwrap().push("first");
                Arc::new(First)
            }
        })
        .unwrap();
    builder
        .register_keyed_async::<Second, Key, _, _, _>(Lifetime::Scoped, (), {
            let trace = trace.clone();
            let gate = gate.clone();
            move |()| {
                let trace = trace.clone();
                let gate = gate.clone();
                async move {
                    trace.lock().unwrap().push("second start");
                    gate.wait().await;
                    trace.lock().unwrap().push("second done");
                    Arc::new(Second)
                }
            }
        })
        .unwrap();
    builder
        .register::<Last, _, _>(Lifetime::Transient, (), {
            let trace = trace.clone();
            move |()| {
                trace.lock().unwrap().push("last");
                Arc::new(Last)
            }
        })
        .unwrap();
    builder
        .register_async::<Combined, _, _, _>(
            Lifetime::Transient,
            (
                (dependency::<First>(), keyed_dependency::<Second, Key>()),
                ((), dependency::<Last>()),
            ),
            {
                let trace = trace.clone();
                move |((_first, _second), ((), _last))| {
                    let trace = trace.clone();
                    async move {
                        trace.lock().unwrap().push("combined");
                        Arc::new(Combined)
                    }
                }
            },
        )
        .unwrap();
    let scope = builder.build().unwrap().scope();
    let wake = Arc::new(WakeCount::default());
    let mut first = Box::pin(scope.resolve_async::<Combined>());
    assert!(poll(first.as_mut(), &wake).is_pending());
    assert_eq!(*trace.lock().unwrap(), ["first", "second start"]);
    drop(first);
    let mut second = Box::pin(scope.resolve_async::<Combined>());
    assert!(poll(second.as_mut(), &wake).is_pending());
    assert_eq!(
        *trace.lock().unwrap(),
        ["first", "second start", "second start"]
    );
    gate.open();
    let _combined = ready(poll(second.as_mut(), &wake));
    assert_eq!(
        *trace.lock().unwrap(),
        [
            "first",
            "second start",
            "second start",
            "second done",
            "last",
            "combined"
        ]
    );
}

#[test]
fn graph_owns_each_factory_across_suspension_container_drop_and_retry() {
    struct FactoryOwner(Arc<AtomicUsize>);
    impl FactoryOwner {
        fn retained(&self) {
            assert_eq!(self.0.load(Ordering::SeqCst), 0);
        }
    }
    impl Drop for FactoryOwner {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    struct AsyncProduct(usize);
    struct SyncProduct(Arc<AsyncProduct>);
    let gate = Arc::new(Gate::default());
    let async_drops = Arc::new(AtomicUsize::new(0));
    let sync_drops = Arc::new(AtomicUsize::new(0));
    let activations = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register_async::<AsyncProduct, _, _, _>(Lifetime::Scoped, (), {
            let owner = FactoryOwner(Arc::clone(&async_drops));
            let gate = Arc::clone(&gate);
            let activations = Arc::clone(&activations);
            move |()| {
                owner.retained();
                let gate = Arc::clone(&gate);
                let value = activations.fetch_add(1, Ordering::SeqCst) + 1;
                async move {
                    gate.wait().await;
                    Arc::new(AsyncProduct(value))
                }
            }
        })
        .unwrap();
    builder
        .register::<SyncProduct, _, _>(Lifetime::Scoped, dependency::<AsyncProduct>(), {
            let owner = FactoryOwner(Arc::clone(&sync_drops));
            move |dep| {
                owner.retained();
                Arc::new(SyncProduct(dep))
            }
        })
        .unwrap();

    let container = builder.build().unwrap();
    let scope = container.scope();
    drop(container);
    assert_eq!(async_drops.load(Ordering::SeqCst), 0);
    assert_eq!(sync_drops.load(Ordering::SeqCst), 0);

    let wake = Arc::new(WakeCount::default());
    let mut first = Box::pin(scope.resolve_async::<SyncProduct>());
    assert!(poll(first.as_mut(), &wake).is_pending());
    drop(first);
    assert_eq!(activations.load(Ordering::SeqCst), 1);
    assert_eq!(async_drops.load(Ordering::SeqCst), 0);
    assert_eq!(sync_drops.load(Ordering::SeqCst), 0);

    let mut second = Box::pin(scope.resolve_async::<SyncProduct>());
    assert!(poll(second.as_mut(), &wake).is_pending());
    gate.open();
    let product = ready(poll(second.as_mut(), &wake));
    assert_eq!(product.0.0, 2);
    drop(second);
    let cached = ready(poll(
        pin!(scope.resolve_async::<SyncProduct>()).as_mut(),
        &wake,
    ));
    assert!(Arc::ptr_eq(&product, &cached));
    drop(scope);
    assert_eq!(async_drops.load(Ordering::SeqCst), 1);
    assert_eq!(sync_drops.load(Ordering::SeqCst), 1);
    assert_eq!(product.0.0, 2);
}
