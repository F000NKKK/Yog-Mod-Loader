use super::support::run;
use yog_di::{Arc, ContainerBuilder, Lifetime, dependency};
use yog_sync::Mutex;

struct Root;
struct RootBridge(Arc<Root>);
struct RootConsumer(Arc<RootBridge>);
struct Scoped;
struct ScopedBridge(Arc<Scoped>);
struct ScopedConsumer(Arc<ScopedBridge>);
struct Unused;

#[test]
fn interleaved_lifetimes_and_forward_declared_dependencies_keep_identity_and_teardown() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<RootConsumer, _, _>(Lifetime::Singleton, dependency::<RootBridge>(), |bridge| {
            Arc::new(RootConsumer(bridge))
        })
        .unwrap();
    builder
        .register_async::<ScopedConsumer, _, _, _>(
            Lifetime::Scoped,
            dependency::<ScopedBridge>(),
            |bridge| async { Arc::new(ScopedConsumer(bridge)) },
        )
        .unwrap();
    builder
        .register::<Unused, _, _>(Lifetime::Scoped, (), |()| Arc::new(Unused))
        .unwrap();
    builder
        .register::<RootBridge, _, _>(Lifetime::Transient, dependency::<Root>(), |root| {
            Arc::new(RootBridge(root))
        })
        .unwrap();
    builder
        .register::<ScopedBridge, _, _>(Lifetime::Transient, dependency::<Scoped>(), |scoped| {
            Arc::new(ScopedBridge(scoped))
        })
        .unwrap();
    builder
        .register::<Root, _, _>(Lifetime::Singleton, (), |()| Arc::new(Root))
        .unwrap();
    builder
        .register::<Scoped, _, _>(Lifetime::Scoped, (), |()| Arc::new(Scoped))
        .unwrap();

    macro_rules! track {
        ($service:ty, $name:literal) => {
            builder
                .on_dispose_async::<$service, _, _>({
                    let events = Arc::clone(&events);
                    move |_| {
                        let events = Arc::clone(&events);
                        async move {
                            events.lock().push($name);
                            Ok(())
                        }
                    }
                })
                .unwrap();
        };
    }
    track!(Root, "root");
    track!(RootConsumer, "root consumer");
    track!(Scoped, "scoped");
    track!(ScopedConsumer, "scoped consumer");
    builder
        .on_dispose_async::<Unused, _, _>(|_| async { panic!("unused scoped slot") })
        .unwrap();

    let mut root = builder.build().unwrap();
    let mut first = root.scope();
    let mut second = root.scope();
    let a = first.resolve::<RootConsumer>().unwrap();
    let b = second.resolve::<RootConsumer>().unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert!(Arc::ptr_eq(&a.0.0, &second.resolve::<Root>().unwrap()));

    let a = run(first.resolve_async::<ScopedConsumer>()).unwrap();
    let b = run(second.resolve_async::<ScopedConsumer>()).unwrap();
    assert!(Arc::ptr_eq(
        &a,
        &run(first.resolve_async::<ScopedConsumer>()).unwrap()
    ));
    assert!(!Arc::ptr_eq(&a, &b));
    assert!(Arc::ptr_eq(&a.0.0, &first.resolve::<Scoped>().unwrap()));
    assert!(Arc::ptr_eq(&b.0.0, &second.resolve::<Scoped>().unwrap()));
    assert!(!Arc::ptr_eq(&a.0.0, &b.0.0));

    run(first.dispose_async()).unwrap();
    run(second.dispose_async()).unwrap();
    assert_eq!(
        *events.lock(),
        ["scoped consumer", "scoped", "scoped consumer", "scoped"]
    );
    drop(first);
    drop(second);
    run(root.dispose_async()).unwrap();
    assert_eq!(
        *events.lock(),
        [
            "scoped consumer",
            "scoped",
            "scoped consumer",
            "scoped",
            "root consumer",
            "root"
        ]
    );
}

#[test]
fn scope_without_cached_services_resolves_transients_and_disposes() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Root, _, _>(Lifetime::Transient, (), |()| Arc::new(Root))
        .unwrap();
    let mut root = builder.build().unwrap();
    let mut scope = root.scope();
    assert!(!Arc::ptr_eq(
        &scope.resolve::<Root>().unwrap(),
        &scope.resolve::<Root>().unwrap()
    ));
    run(scope.dispose_async()).unwrap();
    drop(scope);
    run(root.dispose_async()).unwrap();
}
