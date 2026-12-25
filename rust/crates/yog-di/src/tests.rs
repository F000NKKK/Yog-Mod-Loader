use std::thread;

use yog_sync::Mutex;
use yog_sync::atomic::{AtomicUsize, Ordering};

use super::*;

trait Clock: Send + Sync {
    fn ticks(&self) -> u64;
}

struct FixedClock;

impl Clock for FixedClock {
    fn ticks(&self) -> u64 {
        42
    }
}

struct Application {
    clock: Arc<dyn Clock>,
}

struct Transient;

#[test]
fn typed_trait_constructor_injection_and_lifetimes() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<dyn Clock, _, _>(Lifetime::Singleton, (), |()| Arc::new(FixedClock))
        .unwrap()
        .register::<Application, _, _>(Lifetime::Scoped, dependency::<dyn Clock>(), |clock| {
            Arc::new(Application { clock })
        })
        .unwrap()
        .register::<Transient, _, _>(Lifetime::Transient, (), |()| Arc::new(Transient))
        .unwrap();
    let container = builder.build().unwrap();
    let first = container.scope();
    let second = container.scope();

    let app = first.resolve::<Application>().unwrap();
    let same = first.resolve::<Application>().unwrap();
    let other = second.resolve::<Application>().unwrap();
    assert!(Arc::ptr_eq(&app, &same));
    assert!(!Arc::ptr_eq(&app, &other));
    assert!(Arc::ptr_eq(&app.clock, &other.clock));
    assert_eq!(app.clock.ticks(), 42);

    let one = first.resolve::<Transient>().unwrap();
    let two = first.resolve::<Transient>().unwrap();
    assert!(!Arc::ptr_eq(&one, &two));
    assert!(Arc::ptr_eq(
        &container.scope().resolve::<dyn Clock>().unwrap(),
        &app.clock,
    ));
}

#[test]
fn separate_composition_roots_never_share_singletons() {
    fn container() -> Container {
        let mut builder = ContainerBuilder::new();
        builder
            .register::<FixedClock, _, _>(Lifetime::Singleton, (), |()| Arc::new(FixedClock))
            .unwrap();
        builder.build().unwrap()
    }
    let one = container().scope().resolve::<FixedClock>().unwrap();
    let two = container().scope().resolve::<FixedClock>().unwrap();
    assert!(!Arc::ptr_eq(&one, &two));
}

#[test]
fn duplicate_service_does_not_replace_first_registration() {
    let mut builder = ContainerBuilder::new();
    let original = Arc::new(FixedClock);
    builder.instance(Arc::clone(&original)).unwrap();
    let duplicate = builder.instance(Arc::new(FixedClock)).err().unwrap();
    assert_eq!(
        duplicate,
        Error::DuplicateService(ServiceKey::of::<FixedClock>())
    );
    let root = builder.build().unwrap();
    assert!(Arc::ptr_eq(
        &root.scope().resolve::<FixedClock>().unwrap(),
        &original
    ));
}

struct A;
struct B;
struct C;

#[test]
fn validates_missing_dependency_before_any_factory_runs() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    let mut builder = ContainerBuilder::new();
    builder
        .register::<A, _, _>(Lifetime::Singleton, (), move |()| {
            observed.fetch_add(1, Ordering::Relaxed);
            Arc::new(A)
        })
        .unwrap()
        .register::<B, _, _>(Lifetime::Singleton, dependency::<C>(), |_| Arc::new(B))
        .unwrap();
    assert_eq!(
        builder.build().err().unwrap(),
        Error::MissingService {
            service: ServiceKey::of::<C>(),
            required_by: Some(ServiceKey::of::<B>()),
        }
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn reports_missing_service_at_resolution() {
    let root = ContainerBuilder::new().build().unwrap();
    assert_eq!(
        root.scope().resolve::<A>().err().unwrap(),
        Error::MissingService {
            service: ServiceKey::of::<A>(),
            required_by: None,
        }
    );
}

#[test]
fn reports_entire_cycle() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<A, _, _>(Lifetime::Transient, dependency::<B>(), |_| Arc::new(A))
        .unwrap()
        .register::<B, _, _>(Lifetime::Scoped, dependency::<C>(), |_| Arc::new(B))
        .unwrap()
        .register::<C, _, _>(Lifetime::Singleton, dependency::<A>(), |_| Arc::new(C))
        .unwrap();
    assert_eq!(
        builder.build().err().unwrap(),
        Error::Cycle(vec![
            ServiceKey::of::<A>(),
            ServiceKey::of::<B>(),
            ServiceKey::of::<C>(),
            ServiceKey::of::<A>(),
        ])
    );
}

#[test]
fn reports_self_cycle() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<A, _, _>(Lifetime::Transient, dependency::<A>(), |_| Arc::new(A))
        .unwrap();
    assert_eq!(
        builder.build().err().unwrap(),
        Error::Cycle(vec![ServiceKey::of::<A>(), ServiceKey::of::<A>()])
    );
}

#[test]
fn rejects_scoped_dependency_captured_through_transient() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<A, _, _>(Lifetime::Singleton, dependency::<B>(), |_| Arc::new(A))
        .unwrap()
        .register::<B, _, _>(Lifetime::Transient, dependency::<C>(), |_| Arc::new(B))
        .unwrap()
        .register::<C, _, _>(Lifetime::Scoped, (), |()| Arc::new(C))
        .unwrap();
    assert_eq!(
        builder.build().err().unwrap(),
        Error::CaptiveDependency(vec![
            ServiceKey::of::<A>(),
            ServiceKey::of::<B>(),
            ServiceKey::of::<C>(),
        ])
    );
}

#[test]
fn nested_dependency_sets_support_multiple_factories_and_scoped_consumers() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<A, _, _>(Lifetime::Singleton, (), |()| Arc::new(A))
        .unwrap()
        .register::<B, _, _>(Lifetime::Scoped, (), |()| Arc::new(B))
        .unwrap()
        .register::<C, _, _>(Lifetime::Transient, (), |()| Arc::new(C))
        .unwrap()
        .register::<(Arc<A>, Arc<B>, Arc<C>), _, _>(
            Lifetime::Scoped,
            (dependency::<A>(), (dependency::<B>(), dependency::<C>())),
            |(a, (b, c))| Arc::new((a, b, c)),
        )
        .unwrap();
    let root = builder.build().unwrap();
    let scope = root.scope();
    let resolved = scope.resolve::<(Arc<A>, Arc<B>, Arc<C>)>().unwrap();
    assert!(Arc::ptr_eq(&resolved.0, &scope.resolve::<A>().unwrap()));
    assert!(Arc::ptr_eq(&resolved.1, &scope.resolve::<B>().unwrap()));
    assert!(!Arc::ptr_eq(&resolved.2, &scope.resolve::<C>().unwrap()));
}

#[test]
fn singleton_and_scoped_activations_are_concurrent_once() {
    let singleton_count = Arc::new(AtomicUsize::new(0));
    let scoped_count = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    let count = Arc::clone(&singleton_count);
    builder
        .register::<A, _, _>(Lifetime::Singleton, (), move |()| {
            count.fetch_add(1, Ordering::SeqCst);
            Arc::new(A)
        })
        .unwrap();
    let count = Arc::clone(&scoped_count);
    builder
        .register::<B, _, _>(Lifetime::Scoped, dependency::<A>(), move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            Arc::new(B)
        })
        .unwrap();
    let root = builder.build().unwrap();
    let first = root.scope();
    let second = root.scope();
    let expected_threads = 32;
    thread::scope(|threads| {
        for index in 0..expected_threads {
            let scope = if index % 2 == 0 { &first } else { &second };
            threads.spawn(move || {
                scope.resolve::<B>().unwrap();
                scope.resolve::<A>().unwrap();
            });
        }
    });
    assert_eq!(singleton_count.load(Ordering::SeqCst), 1);
    assert_eq!(scoped_count.load(Ordering::SeqCst), 2);
}

#[test]
fn failed_activation_is_not_cached() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&attempts);
    let mut builder = ContainerBuilder::new();
    builder
        .try_register::<A, _, _>(Lifetime::Singleton, (), move |()| {
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(Error::factory::<A>("unavailable"))
            } else {
                Ok(Arc::new(A))
            }
        })
        .unwrap();
    let root = builder.build().unwrap();
    let scope = root.scope();
    assert_eq!(
        scope.resolve::<A>().err().unwrap(),
        Error::factory::<A>("unavailable")
    );
    let ready = scope.resolve::<A>().unwrap();
    assert!(Arc::ptr_eq(&ready, &scope.resolve::<A>().unwrap()));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

struct Tracked<Tag> {
    log: Arc<Mutex<Vec<usize>>>,
    id: usize,
    _tag: std::marker::PhantomData<Tag>,
}

impl<Tag> Drop for Tracked<Tag> {
    fn drop(&mut self) {
        self.log.lock().push(self.id);
    }
}

#[test]
fn scope_releases_consumers_before_dependencies_and_keeps_escaped_handles() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    let output = Arc::clone(&log);
    builder
        .register::<Tracked<B>, _, _>(Lifetime::Scoped, dependency::<Tracked<A>>(), move |_| {
            Arc::new(Tracked {
                id: 2,
                log: Arc::clone(&output),
                _tag: std::marker::PhantomData,
            })
        })
        .unwrap();
    builder
        .register::<Transient, _, _>(Lifetime::Transient, (), |()| Arc::new(Transient))
        .unwrap();
    let output = Arc::clone(&log);
    builder
        .register::<Tracked<A>, _, _>(Lifetime::Scoped, (), move |()| {
            Arc::new(Tracked {
                id: 1,
                log: Arc::clone(&output),
                _tag: std::marker::PhantomData,
            })
        })
        .unwrap();
    let root = builder.build().unwrap();
    {
        let scope = root.scope();
        scope.resolve::<Tracked<B>>().unwrap();
    }
    assert_eq!(*log.lock(), vec![2, 1]);

    let escaped = {
        let scope = root.scope();
        scope.resolve::<Tracked<A>>().unwrap()
    };
    assert_eq!(*log.lock(), vec![2, 1]);
    drop(escaped);
    assert_eq!(*log.lock(), vec![2, 1, 1]);
}
