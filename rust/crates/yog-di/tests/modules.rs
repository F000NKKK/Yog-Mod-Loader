mod support;

use std::{
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering},
};
use support::{Gate, WakeCount, poll, ready, run};
use yog_di::{Arc, ContainerBuilder, Error, Lifetime, Module, ServiceKey, dependency};
use yog_sync::Mutex;

trait Resource: Send + Sync {
    fn number(&self) -> u32;
}

struct Connection(u32);
impl Resource for Connection {
    fn number(&self) -> u32 {
        self.0
    }
}

struct Consumer(Arc<dyn Resource>);
struct Extra;
struct Local;

struct ResourceModule {
    gate: Arc<Gate>,
    calls: Arc<AtomicUsize>,
    events: Arc<Mutex<Vec<&'static str>>>,
}

impl Module for ResourceModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        let gate = Arc::clone(&self.gate);
        let calls = Arc::clone(&self.calls);
        builder.register_async::<dyn Resource, _, _, _>(Lifetime::Singleton, (), move |()| {
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                gate.wait().await;
                Arc::new(Connection(42)) as Arc<dyn Resource>
            }
        })?;
        let events = Arc::clone(&self.events);
        builder.on_dispose_async::<dyn Resource, _, _>(move |resource| {
            let events = Arc::clone(&events);
            async move {
                assert_eq!(resource.number(), 42);
                events.lock().push("resource");
                Ok(())
            }
        })?;
        Ok(())
    }
}

struct ConsumerModule {
    events: Arc<Mutex<Vec<&'static str>>>,
}

impl Module for ConsumerModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        builder.register::<Consumer, _, _>(
            Lifetime::Scoped,
            dependency::<dyn Resource>(),
            |resource| Arc::new(Consumer(resource)),
        )?;
        let events = Arc::clone(&self.events);
        builder.on_dispose_async::<Consumer, _, _>(move |consumer| {
            let events = Arc::clone(&events);
            async move {
                assert_eq!(consumer.0.number(), 42);
                events.lock().push("consumer");
                Ok(())
            }
        })?;
        Ok(())
    }
}

struct FeatureModule {
    consumer: ConsumerModule,
    resource: ResourceModule,
}

impl Module for FeatureModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        // The consumer can precede its dependency; validate the final graph.
        builder.register_module(&self.consumer)?;
        builder.register_module(&self.resource)?;
        Ok(())
    }
}

#[test]
fn nested_modules_keep_async_activation_and_reverse_disposal() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let gate = Arc::new(Gate::default());
    let feature = FeatureModule {
        consumer: ConsumerModule {
            events: Arc::clone(&events),
        },
        resource: ResourceModule {
            gate: Arc::clone(&gate),
            calls: Arc::clone(&calls),
            events: Arc::clone(&events),
        },
    };
    let mut builder = ContainerBuilder::new();
    builder.register_module(&feature).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let mut root = builder.build().unwrap();
    let mut first = root.scope();
    let mut second = root.scope();
    assert_eq!(
        first.resolve::<Consumer>().err(),
        Some(Error::AsyncActivationRequired(ServiceKey::of::<Consumer>()))
    );
    let wake = Arc::new(WakeCount::default());
    let (a, b) = {
        let mut a = pin!(first.resolve_async::<Consumer>());
        let mut b = pin!(second.resolve_async::<Consumer>());
        assert!(poll(a.as_mut(), &wake).is_pending());
        assert!(poll(b.as_mut(), &wake).is_pending());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        gate.open();
        (
            ready(poll(a.as_mut(), &wake)),
            ready(poll(b.as_mut(), &wake)),
        )
    };
    assert!(!Arc::ptr_eq(&a, &b));
    assert!(Arc::ptr_eq(&a.0, &b.0));
    assert_eq!(a.0.number(), 42);
    run(first.dispose_async()).unwrap();
    run(second.dispose_async()).unwrap();
    drop(first);
    drop(second);
    run(root.dispose_async()).unwrap();
    assert_eq!(*events.lock(), ["consumer", "consumer", "resource"]);
}

struct CollisionModule;
impl Module for CollisionModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        builder.register::<Extra, _, _>(Lifetime::Singleton, (), |()| Arc::new(Extra))?;
        builder.register::<Local, _, _>(Lifetime::Singleton, (), |()| Arc::new(Local))?;
        Ok(())
    }
}

struct FailedModule;
impl Module for FailedModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        builder.register::<Extra, _, _>(Lifetime::Singleton, (), |()| Arc::new(Extra))?;
        builder.register::<Extra, _, _>(Lifetime::Singleton, (), |()| Arc::new(Extra))?;
        Ok(())
    }
}

struct NestedConflictModule;
impl Module for NestedConflictModule {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        builder.register::<Extra, _, _>(Lifetime::Singleton, (), |()| Arc::new(Extra))?;
        builder.register_module(&CollisionModule)?;
        Ok(())
    }
}

#[test]
fn collision_or_failed_load_does_not_partially_merge() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Local, _, _>(Lifetime::Singleton, (), |()| Arc::new(Local))
        .unwrap();
    let dynamic: &dyn Module = &CollisionModule;
    assert_eq!(
        builder.register_module(dynamic).err(),
        Some(Error::DuplicateService(ServiceKey::of::<Local>()))
    );
    assert_eq!(
        builder.register_module(&FailedModule).err(),
        Some(Error::DuplicateService(ServiceKey::of::<Extra>()))
    );
    assert_eq!(
        builder.register_module(&NestedConflictModule).err(),
        Some(Error::DuplicateService(ServiceKey::of::<Extra>()))
    );
    let root = builder.build().unwrap();
    assert!(root.scope().resolve::<Local>().is_ok());
    assert_eq!(
        root.scope().resolve::<Extra>().err(),
        Some(Error::MissingService {
            service: ServiceKey::of::<Extra>(),
            required_by: None
        })
    );
}

struct CycleA;
struct CycleB;
struct ModuleA;
impl Module for ModuleA {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        builder.register::<CycleA, _, _>(Lifetime::Transient, dependency::<CycleB>(), |_| {
            Arc::new(CycleA)
        })?;
        Ok(())
    }
}
struct ModuleB;
impl Module for ModuleB {
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
        builder.register::<CycleB, _, _>(Lifetime::Transient, dependency::<CycleA>(), |_| {
            Arc::new(CycleB)
        })?;
        Ok(())
    }
}

#[test]
fn graph_validation_crosses_module_boundaries() {
    let mut builder = ContainerBuilder::new();
    builder.register_module(&ModuleA).unwrap();
    builder.register_module(&ModuleB).unwrap();
    assert_eq!(
        builder.build().err(),
        Some(Error::Cycle(vec![
            ServiceKey::of::<CycleA>(),
            ServiceKey::of::<CycleB>(),
            ServiceKey::of::<CycleA>()
        ]))
    );
}

#[cfg(panic = "unwind")]
#[test]
fn unwinding_module_does_not_publish_staged_descriptors() {
    struct PanicModule;
    impl Module for PanicModule {
        fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error> {
            builder.register::<Extra, _, _>(Lifetime::Singleton, (), |()| Arc::new(Extra))?;
            panic!("module configuration failed");
        }
    }
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Local, _, _>(Lifetime::Singleton, (), |()| Arc::new(Local))
        .unwrap();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = builder.register_module(&PanicModule);
        }))
        .is_err()
    );
    let root = builder.build().unwrap();
    assert!(root.scope().resolve::<Local>().is_ok());
    assert_eq!(
        root.scope().resolve::<Extra>().err(),
        Some(Error::MissingService {
            service: ServiceKey::of::<Extra>(),
            required_by: None,
        })
    );
}
