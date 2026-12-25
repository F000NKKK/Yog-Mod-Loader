mod scope_layout;
mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use support::{Gate, WakeCount, poll, ready, run};
use yog_di::{Arc, ContainerBuilder, Error, Lifetime, ServiceKey, dependency};
use yog_sync::Mutex;

trait Resource: Send + Sync {
    fn number(&self) -> u32;
}

struct Connection;
impl Resource for Connection {
    fn number(&self) -> u32 {
        42
    }
}

struct RootConsumer(Arc<dyn Resource>);
struct ScopedDependency;
struct ScopedConsumer(Arc<ScopedDependency>);
struct Unused;
struct Transient;

#[test]
fn explicit_teardown_is_typed_owned_and_reverse_dependency_ordered() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<dyn Resource, _, _>(Lifetime::Singleton, (), |()| Arc::new(Connection))
        .unwrap();
    builder
        .register::<RootConsumer, _, _>(
            Lifetime::Singleton,
            dependency::<dyn Resource>(),
            |resource| Arc::new(RootConsumer(resource)),
        )
        .unwrap();
    builder
        .register::<ScopedDependency, _, _>(Lifetime::Scoped, (), |()| Arc::new(ScopedDependency))
        .unwrap();
    builder
        .register_async::<ScopedConsumer, _, _, _>(
            Lifetime::Scoped,
            dependency::<ScopedDependency>(),
            |dep| async move { Arc::new(ScopedConsumer(dep)) },
        )
        .unwrap();
    builder
        .register::<Unused, _, _>(Lifetime::Scoped, (), |()| Arc::new(Unused))
        .unwrap();
    builder
        .on_dispose_async::<dyn Resource, _, _>({
            let events = Arc::clone(&events);
            move |resource| {
                let events = Arc::clone(&events);
                async move {
                    assert_eq!(resource.number(), 42);
                    events.lock().push("root dependency");
                    Ok(())
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_async::<RootConsumer, _, _>({
            let events = Arc::clone(&events);
            move |consumer| {
                let events = Arc::clone(&events);
                async move {
                    assert_eq!(consumer.0.number(), 42);
                    events.lock().push("root consumer");
                    Ok(())
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_async::<ScopedDependency, _, _>({
            let events = Arc::clone(&events);
            move |_| {
                let events = Arc::clone(&events);
                async move {
                    events.lock().push("scoped dependency");
                    Ok(())
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_async::<ScopedConsumer, _, _>({
            let events = Arc::clone(&events);
            move |consumer| {
                let events = Arc::clone(&events);
                async move {
                    assert!(Arc::strong_count(&consumer.0) >= 2);
                    events.lock().push("scoped consumer");
                    Ok(())
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_async::<Unused, _, _>(|_| async { panic!("unused service cannot be disposed") })
        .unwrap();

    let mut root = builder.build().unwrap();
    let mut scope = root.scope();
    let escaped = run(scope.resolve_async::<ScopedConsumer>()).unwrap();
    let root_handle = scope.resolve::<RootConsumer>().unwrap();
    assert_eq!(run(root.dispose_async()), Err(Error::ContainerInUse));
    run(scope.dispose_async()).unwrap();
    run(scope.dispose_async()).unwrap();
    assert_eq!(*events.lock(), ["scoped consumer", "scoped dependency"]);
    assert_eq!(
        scope.resolve::<ScopedDependency>().err(),
        Some(Error::ScopeDisposed)
    );
    assert_eq!(
        run(scope.resolve_async::<ScopedConsumer>()).err(),
        Some(Error::ScopeDisposed)
    );
    assert_eq!(Arc::strong_count(&escaped), 1);
    drop(scope);

    let clone = root.clone();
    assert_eq!(run(root.dispose_async()), Err(Error::ContainerInUse));
    drop(clone);
    run(root.dispose_async()).unwrap();
    run(root.dispose_async()).unwrap();
    assert_eq!(
        *events.lock(),
        [
            "scoped consumer",
            "scoped dependency",
            "root consumer",
            "root dependency"
        ]
    );
    assert_eq!(root.try_scope().err(), Some(Error::ContainerDisposed));
    // Disposal is a registered logical operation, not forced Arc destruction.
    assert_eq!(root_handle.0.number(), 42);
}

#[test]
fn cancelled_disposal_wait_resumes_the_same_callback_and_preserves_order() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<ScopedDependency, _, _>(Lifetime::Scoped, (), |()| Arc::new(ScopedDependency))
        .unwrap();
    builder
        .register::<ScopedConsumer, _, _>(Lifetime::Scoped, dependency::<ScopedDependency>(), |d| {
            Arc::new(ScopedConsumer(d))
        })
        .unwrap();
    builder
        .on_dispose_async::<ScopedConsumer, _, _>({
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            let events = Arc::clone(&events);
            move |_| {
                let gate = Arc::clone(&gate);
                let calls = Arc::clone(&calls);
                let events = Arc::clone(&events);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    gate.wait().await;
                    events.lock().push("consumer");
                    Ok(())
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_async::<ScopedDependency, _, _>({
            let events = Arc::clone(&events);
            move |_| {
                let events = Arc::clone(&events);
                async move {
                    events.lock().push("dependency");
                    Ok(())
                }
            }
        })
        .unwrap();
    let mut scope = builder.build().unwrap().scope();
    scope.resolve::<ScopedConsumer>().unwrap();
    let first_wake = Arc::new(WakeCount::default());
    let mut first = Box::pin(scope.dispose_async());
    assert!(poll(first.as_mut(), &first_wake).is_pending());
    drop(first);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(events.lock().is_empty());
    assert_eq!(
        scope.resolve::<ScopedConsumer>().err(),
        Some(Error::ScopeDisposed)
    );

    let second_wake = Arc::new(WakeCount::default());
    let mut second = Box::pin(scope.dispose_async());
    assert!(poll(second.as_mut(), &second_wake).is_pending());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    gate.open();
    assert_eq!(first_wake.0.load(Ordering::SeqCst), 0);
    assert_eq!(second_wake.0.load(Ordering::SeqCst), 1);
    ready(poll(second.as_mut(), &second_wake));
    drop(second);
    run(scope.dispose_async()).unwrap();
    assert_eq!(*events.lock(), ["consumer", "dependency"]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn failures_are_aggregated_without_skipping_other_activated_services() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<ScopedDependency, _, _>(Lifetime::Scoped, (), |()| Arc::new(ScopedDependency))
        .unwrap();
    builder
        .register::<ScopedConsumer, _, _>(Lifetime::Scoped, dependency::<ScopedDependency>(), |d| {
            Arc::new(ScopedConsumer(d))
        })
        .unwrap();
    builder
        .on_dispose_async::<ScopedConsumer, _, _>({
            let events = Arc::clone(&events);
            move |_| {
                let events = Arc::clone(&events);
                async move {
                    events.lock().push(1);
                    Err(Error::disposer::<ScopedConsumer>("consumer"))
                }
            }
        })
        .unwrap();
    builder
        .on_dispose_async::<ScopedDependency, _, _>({
            let events = Arc::clone(&events);
            move |_| {
                let events = Arc::clone(&events);
                async move {
                    events.lock().push(2);
                    Err(Error::disposer::<ScopedDependency>("dependency"))
                }
            }
        })
        .unwrap();
    let mut scope = builder.build().unwrap().scope();
    scope.resolve::<ScopedConsumer>().unwrap();
    let expected = Error::DisposalFailed(vec![
        (
            ServiceKey::of::<ScopedConsumer>(),
            Error::disposer::<ScopedConsumer>("consumer"),
        ),
        (
            ServiceKey::of::<ScopedDependency>(),
            Error::disposer::<ScopedDependency>("dependency"),
        ),
    ]);
    assert_eq!(run(scope.dispose_async()), Err(expected.clone()));
    assert_eq!(run(scope.dispose_async()), Err(expected));
    assert_eq!(*events.lock(), [1, 2]);
}

#[test]
fn transient_duplicate_and_missing_disposers_are_rejected() {
    let mut builder = ContainerBuilder::new();
    assert!(matches!(
        builder.on_dispose_async::<Unused, _, _>(|_| async { Ok(()) }),
        Err(Error::MissingService { .. })
    ));
    builder
        .register::<Transient, _, _>(Lifetime::Transient, (), |()| Arc::new(Transient))
        .unwrap();
    assert!(
        matches!(builder.on_dispose_async::<Transient, _, _>(|_| async { Ok(()) }), Err(Error::TransientDisposer(key)) if key==ServiceKey::of::<Transient>())
    );
    builder
        .register::<ScopedDependency, _, _>(Lifetime::Scoped, (), |()| Arc::new(ScopedDependency))
        .unwrap();
    builder
        .on_dispose_async::<ScopedDependency, _, _>(|_| async { Ok(()) })
        .unwrap();
    assert!(
        matches!(builder.on_dispose_async::<ScopedDependency, _, _>(|_| async { Ok(()) }), Err(Error::DuplicateDisposer(key)) if key==ServiceKey::of::<ScopedDependency>())
    );
}

#[test]
fn dropping_an_owner_never_blocks_or_invokes_an_async_callback() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<ScopedDependency, _, _>(Lifetime::Scoped, (), |()| Arc::new(ScopedDependency))
        .unwrap();
    builder
        .on_dispose_async::<ScopedDependency, _, _>({
            let calls = Arc::clone(&calls);
            move |_| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    std::future::pending().await
                }
            }
        })
        .unwrap();
    let scope = builder.build().unwrap().scope();
    scope.resolve::<ScopedDependency>().unwrap();
    drop(scope);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn unwind_in_callback_construction_or_poll_does_not_skip_other_services() {
    struct Leaf;
    struct Middle(Arc<Leaf>);
    struct Top(Arc<Middle>);
    let called = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Leaf, _, _>(Lifetime::Scoped, (), |()| Arc::new(Leaf))
        .unwrap();
    builder
        .register::<Middle, _, _>(Lifetime::Scoped, dependency::<Leaf>(), |leaf| {
            Arc::new(Middle(leaf))
        })
        .unwrap();
    builder
        .register::<Top, _, _>(Lifetime::Scoped, dependency::<Middle>(), |middle| {
            Arc::new(Top(middle))
        })
        .unwrap();
    builder
        .on_dispose_async::<Top, _, std::future::Ready<Result<(), Error>>>(|top| {
            assert!(Arc::strong_count(&top.0) >= 2);
            panic!("construct panic")
        })
        .unwrap();
    builder
        .on_dispose_async::<Middle, _, _>(|middle| async move {
            assert!(Arc::strong_count(&middle.0) >= 2);
            panic!("poll panic")
        })
        .unwrap();
    builder
        .on_dispose_async::<Leaf, _, _>({
            let called = Arc::clone(&called);
            move |_| {
                let called = Arc::clone(&called);
                async move {
                    called.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            }
        })
        .unwrap();
    let mut scope = builder.build().unwrap().scope();
    scope.resolve::<Top>().unwrap();
    let expected = Error::DisposalFailed(vec![
        (
            ServiceKey::of::<Top>(),
            Error::disposer::<Top>("construct panic"),
        ),
        (
            ServiceKey::of::<Middle>(),
            Error::disposer::<Middle>("poll panic"),
        ),
    ]);
    assert_eq!(run(scope.dispose_async()), Err(expected.clone()));
    assert_eq!(run(scope.dispose_async()), Err(expected));
    assert_eq!(called.load(Ordering::SeqCst), 1);
}

#[test]
fn singleton_disposal_can_suspend_and_resume_without_reopening_root() {
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<ScopedDependency, _, _>(Lifetime::Singleton, (), |()| {
            Arc::new(ScopedDependency)
        })
        .unwrap();
    builder
        .on_dispose_async::<ScopedDependency, _, _>({
            let gate = Arc::clone(&gate);
            let calls = Arc::clone(&calls);
            move |_| {
                let gate = Arc::clone(&gate);
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    gate.wait().await;
                    Ok(())
                }
            }
        })
        .unwrap();
    let mut root = builder.build().unwrap();
    root.scope().resolve::<ScopedDependency>().unwrap();
    let mut first = Box::pin(root.dispose_async());
    let wake = Arc::new(WakeCount::default());
    assert!(poll(first.as_mut(), &wake).is_pending());
    drop(first);
    assert_eq!(root.try_scope().err(), Some(Error::ContainerDisposed));
    // The suspended callback and its retained result may move to another
    // worker. The exclusive root prevents concurrent mutation.
    let root = std::thread::scope(|workers| {
        let handle = workers.spawn(move || {
            run(root.dispose_async()).unwrap();
            root
        });
        gate.open();
        handle.join().unwrap()
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(root.try_scope().err(), Some(Error::ContainerDisposed));
}

#[test]
fn existing_native_scheduler_drains_di_without_blocking_a_worker() {
    use std::{num::NonZeroUsize, time::Duration};
    use yog_script_runtime::{DriverPlan, Scheduler, SchedulerPlan, TaskCompletionSource};

    let gate = TaskCompletionSource::new();
    let input = gate.task();
    let (entered, observed) = std::sync::mpsc::channel();
    let mut builder = ContainerBuilder::new();
    builder
        .register::<ScopedDependency, _, _>(Lifetime::Scoped, (), |()| Arc::new(ScopedDependency))
        .unwrap();
    builder
        .on_dispose_async::<ScopedDependency, _, _>(move |_| {
            let input = input.clone();
            let entered = entered.clone();
            async move {
                entered.send(()).unwrap();
                input
                    .observe()
                    .await
                    .map_err(|error| Error::disposer::<ScopedDependency>(error.to_string()))?;
                Ok(())
            }
        })
        .unwrap();
    let root = builder.build().unwrap();
    let scheduler = Scheduler::from_plan(SchedulerPlan::new(
        NonZeroUsize::new(2).unwrap(),
        DriverPlan::Compute,
    ))
    .unwrap();
    let disposals: Vec<_> = (0..32)
        .map(|_| {
            let mut scope = root.scope();
            scope.resolve::<ScopedDependency>().unwrap();
            scheduler
                .spawn(async move { scope.dispose_async().await })
                .task()
        })
        .collect();
    // All thirty-two callbacks suspend on only two worker threads.
    for _ in &disposals {
        observed.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    assert!(disposals.iter().all(|task| !task.is_completed()));
    // The existing worker pool executes unrelated work while the disposers
    // are suspended. No additional executor or thread is needed by DI.
    let independent = scheduler.spawn(async { 7 }).task();
    assert_eq!(*run(independent.observe()).unwrap(), 7);
    gate.try_set_result(());
    for disposal in disposals {
        assert_eq!(*run(disposal.observe()).unwrap(), Ok(()));
    }
    scheduler.shutdown(Duration::from_secs(1));
}
