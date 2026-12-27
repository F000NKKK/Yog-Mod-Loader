mod support;

use std::{
    marker::PhantomData,
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering},
};
use support::{Gate, WakeCount, poll, ready, run};
use yog_di::{
    Arc, ContainerBuilder, Error, Lifetime, Module, ServiceKey, dependency, keyed_dependency,
};
use yog_sync::Mutex;

trait Clock: Send + Sync {
    fn ticks(&self) -> u32;
}

struct Fixed(u32);
impl Clock for Fixed {
    fn ticks(&self) -> u32 {
        self.0
    }
}

struct Primary;
struct Secondary;
struct Tagged<T>(PhantomData<T>);
struct Consumer(Arc<dyn Clock>, Arc<dyn Clock>);

#[test]
fn same_service_has_independent_exact_key_and_lifetime() {
    let mut builder = ContainerBuilder::new();
    builder.instance::<dyn Clock>(Arc::new(Fixed(1))).unwrap();
    builder
        .keyed_instance::<dyn Clock, Primary>(Arc::new(Fixed(2)))
        .unwrap();
    builder
        .register_keyed::<dyn Clock, Tagged<Tagged<Secondary>>, _, _>(Lifetime::Scoped, (), |()| {
            Arc::new(Fixed(3))
        })
        .unwrap();
    builder
        .register::<Consumer, _, _>(
            Lifetime::Scoped,
            (
                dependency::<dyn Clock>(),
                keyed_dependency::<dyn Clock, Primary>(),
            ),
            |(default, primary)| Arc::new(Consumer(default, primary)),
        )
        .unwrap();
    let duplicate = builder
        .keyed_instance::<dyn Clock, Primary>(Arc::new(Fixed(9)))
        .err()
        .unwrap();
    assert_eq!(
        duplicate,
        Error::DuplicateService(ServiceKey::keyed::<dyn Clock, Primary>())
    );
    let root = builder.build().unwrap();
    let one = root.scope();
    let two = root.scope();
    let consumer = one.resolve::<Consumer>().unwrap();
    assert_eq!((consumer.0.ticks(), consumer.1.ticks()), (1, 2));
    assert!(Arc::ptr_eq(
        &consumer.1,
        &two.resolve_keyed::<dyn Clock, Primary>().unwrap()
    ));
    let scoped = one
        .resolve_keyed::<dyn Clock, Tagged<Tagged<Secondary>>>()
        .unwrap();
    assert_eq!(scoped.ticks(), 3);
    assert!(Arc::ptr_eq(
        &scoped,
        &one.resolve_keyed::<dyn Clock, Tagged<Tagged<Secondary>>>()
            .unwrap()
    ));
    assert!(!Arc::ptr_eq(
        &scoped,
        &two.resolve_keyed::<dyn Clock, Tagged<Tagged<Secondary>>>()
            .unwrap()
    ));
    assert_eq!(
        one.resolve_keyed::<dyn Clock, Secondary>().err(),
        Some(Error::MissingService {
            service: ServiceKey::keyed::<dyn Clock, Secondary>(),
            required_by: None
        })
    );
}

#[test]
fn qualified_async_activation_shares_exact_slot_and_releases_in_reverse_order() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    builder
        .register_keyed_async::<dyn Clock, Primary, _, _, _>(Lifetime::Singleton, (), {
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            move |()| {
                let gate = Arc::clone(&gate);
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    gate.wait().await;
                    Arc::new(Fixed(4)) as Arc<dyn Clock>
                }
            }
        })
        .unwrap();
    builder
        .register_keyed::<dyn Clock, Secondary, _, _>(Lifetime::Singleton, (), |()| {
            Arc::new(Fixed(5))
        })
        .unwrap();
    builder
        .register_keyed_async::<Consumer, Primary, _, _, _>(
            Lifetime::Scoped,
            (
                keyed_dependency::<dyn Clock, Primary>(),
                keyed_dependency::<dyn Clock, Secondary>(),
            ),
            |(a, b)| async { Arc::new(Consumer(a, b)) },
        )
        .unwrap();
    builder
        .on_dispose_keyed_async::<Consumer, Primary, _, _>({
            let events = Arc::clone(&events);
            move |_| {
                let events = Arc::clone(&events);
                async move {
                    events.lock().push("consumer");
                    Ok(())
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_keyed_async::<dyn Clock, Primary, _, _>({
            let events = Arc::clone(&events);
            move |_| {
                let events = Arc::clone(&events);
                async move {
                    events.lock().push("primary");
                    Ok(())
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_keyed_async::<dyn Clock, Secondary, _, _>({
            let events = Arc::clone(&events);
            move |_| {
                let events = Arc::clone(&events);
                async move {
                    events.lock().push("secondary");
                    Ok(())
                }
            }
        })
        .unwrap();
    let mut root = builder.build().unwrap();
    let mut one = root.scope();
    let mut two = root.scope();
    assert_eq!(
        one.resolve_keyed::<Consumer, Primary>().err(),
        Some(Error::AsyncActivationRequired(ServiceKey::keyed::<
            Consumer,
            Primary,
        >()))
    );
    {
        let w = Arc::new(WakeCount::default());
        let mut a = pin!(one.resolve_keyed_async::<Consumer, Primary>());
        let mut b = pin!(two.resolve_keyed_async::<Consumer, Primary>());
        assert!(poll(a.as_mut(), &w).is_pending());
        assert!(poll(b.as_mut(), &w).is_pending());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        gate.open();
        let a = ready(poll(a.as_mut(), &w));
        let b = ready(poll(b.as_mut(), &w));
        assert!(Arc::ptr_eq(&a.0, &b.0));
        assert!(Arc::ptr_eq(&a.1, &b.1));
        assert!(!Arc::ptr_eq(&a, &b));
        assert_eq!((a.0.ticks(), a.1.ticks()), (4, 5));
    }
    run(one.dispose_async()).unwrap();
    run(two.dispose_async()).unwrap();
    drop(one);
    drop(two);
    run(root.dispose_async()).unwrap();
    assert_eq!(
        *events.lock(),
        vec!["consumer", "consumer", "secondary", "primary"]
    );
}

#[test]
fn graph_validation_never_falls_back_to_unqualified_or_other_key() {
    let mut missing = ContainerBuilder::new();
    missing.instance::<dyn Clock>(Arc::new(Fixed(1))).unwrap();
    missing
        .register_keyed::<dyn Clock, Primary, _, _>(
            Lifetime::Transient,
            keyed_dependency::<dyn Clock, Secondary>(),
            |clock| clock,
        )
        .unwrap();
    assert_eq!(
        missing.build().err(),
        Some(Error::MissingService {
            service: ServiceKey::keyed::<dyn Clock, Secondary>(),
            required_by: Some(ServiceKey::keyed::<dyn Clock, Primary>())
        })
    );
    let mut cycle = ContainerBuilder::new();
    cycle
        .register_keyed::<dyn Clock, Primary, _, _>(
            Lifetime::Transient,
            keyed_dependency::<dyn Clock, Secondary>(),
            |clock| clock,
        )
        .unwrap();
    cycle
        .register_keyed::<dyn Clock, Secondary, _, _>(
            Lifetime::Transient,
            keyed_dependency::<dyn Clock, Primary>(),
            |clock| clock,
        )
        .unwrap();
    assert_eq!(
        cycle.build().err(),
        Some(Error::Cycle(vec![
            ServiceKey::keyed::<dyn Clock, Primary>(),
            ServiceKey::keyed::<dyn Clock, Secondary>(),
            ServiceKey::keyed::<dyn Clock, Primary>()
        ]))
    );
    let mut captive = ContainerBuilder::new();
    captive
        .register_keyed::<dyn Clock, Primary, _, _>(Lifetime::Scoped, (), |()| Arc::new(Fixed(3)))
        .unwrap();
    captive
        .register_keyed::<dyn Clock, Secondary, _, _>(
            Lifetime::Singleton,
            keyed_dependency::<dyn Clock, Primary>(),
            |clock| clock,
        )
        .unwrap();
    assert_eq!(
        captive.build().err(),
        Some(Error::CaptiveDependency(vec![
            ServiceKey::keyed::<dyn Clock, Secondary>(),
            ServiceKey::keyed::<dyn Clock, Primary>()
        ]))
    );
}

struct QualifiedModule;
impl Module for QualifiedModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        builder.keyed_instance::<dyn Clock, Secondary>(Arc::new(Fixed(2)))?;
        builder.keyed_instance::<dyn Clock, Primary>(Arc::new(Fixed(1)))?;
        Ok(())
    }
}

#[test]
fn module_collision_is_atomic_by_exact_key() {
    let mut builder = ContainerBuilder::new();
    builder
        .keyed_instance::<dyn Clock, Primary>(Arc::new(Fixed(9)))
        .unwrap();
    assert_eq!(
        builder.register_module(&QualifiedModule).err(),
        Some(Error::DuplicateService(ServiceKey::keyed::<
            dyn Clock,
            Primary,
        >()))
    );
    let scope = builder.build().unwrap().scope();
    assert_eq!(
        scope.resolve_keyed::<dyn Clock, Primary>().unwrap().ticks(),
        9
    );
    assert!(scope.resolve_keyed::<dyn Clock, Secondary>().is_err());
}

#[test]
fn registration_probes_are_exact_metadata_and_never_activate_services() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register_keyed_async::<dyn Clock, Tagged<Tagged<Primary>>, _, _, _>(
            Lifetime::Singleton,
            (),
            {
                let calls = calls.clone();
                move |()| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async { Arc::new(Fixed(4)) as Arc<dyn Clock> }
                }
            },
        )
        .unwrap();
    builder
        .register::<u32, _, _>(Lifetime::Scoped, (), {
            let calls = calls.clone();
            move |()| {
                calls.fetch_add(1, Ordering::SeqCst);
                Arc::new(7)
            }
        })
        .unwrap();
    let mut root = builder.build().unwrap();
    let mut scope = root.scope();
    assert!(root.is_registered_keyed::<dyn Clock, Tagged<Tagged<Primary>>>());
    assert!(scope.is_registered_keyed::<dyn Clock, Tagged<Tagged<Primary>>>());
    assert!(!root.is_registered::<dyn Clock>());
    assert!(!scope.is_registered::<dyn Clock>());
    assert!(root.is_registered::<u32>());
    assert!(scope.is_registered::<u32>());
    assert!(!root.is_registered_keyed::<dyn Clock, Tagged<Primary>>());
    assert!(!scope.is_registered_keyed::<dyn Clock, Tagged<Tagged<Secondary>>>());
    std::thread::scope(|threads| {
        for _ in 0..8 {
            let scope = &scope;
            threads.spawn(move || {
                for _ in 0..1000 {
                    assert!(scope.is_registered_keyed::<dyn Clock, Tagged<Tagged<Primary>>>());
                    assert!(!scope.is_registered::<dyn Clock>());
                }
            });
        }
    });
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    run(scope.dispose_async()).unwrap();
    assert!(scope.is_registered_keyed::<dyn Clock, Tagged<Tagged<Primary>>>());
    assert_eq!(
        scope
            .resolve_keyed::<dyn Clock, Tagged<Tagged<Primary>>>()
            .err(),
        Some(Error::ScopeDisposed)
    );
    drop(scope);
    run(root.dispose_async()).unwrap();
    assert!(root.is_registered_keyed::<dyn Clock, Tagged<Tagged<Primary>>>());
    assert_eq!(root.try_scope().err(), Some(Error::ContainerDisposed));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn concurrent_cached_sync_resolution_returns_only_typed_owners() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register_keyed::<dyn Clock, Primary, _, _>(Lifetime::Scoped, (), {
            let calls = Arc::clone(&calls);
            move |()| {
                calls.fetch_add(1, Ordering::SeqCst);
                Arc::new(Fixed(7))
            }
        })
        .unwrap();
    let root = builder.build().unwrap();
    let scope = root.scope();
    let expected = scope.resolve_keyed::<dyn Clock, Primary>().unwrap();
    std::thread::scope(|threads| {
        for _ in 0..8 {
            let scope = &scope;
            let expected = &expected;
            threads.spawn(move || {
                for _ in 0..1_024 {
                    let actual = scope.resolve_keyed::<dyn Clock, Primary>().unwrap();
                    let asynchronous =
                        run(scope.resolve_keyed_async::<dyn Clock, Primary>()).unwrap();
                    assert!(Arc::ptr_eq(expected, &actual));
                    assert!(Arc::ptr_eq(expected, &asynchronous));
                    assert_eq!(actual.ticks(), 7);
                }
            });
        }
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(Arc::strong_count(&expected), 2);
    drop(scope);
    assert_eq!(Arc::strong_count(&expected), 1);
}
