#![cfg(panic = "unwind")]

use std::{
    future::Future,
    pin::{Pin, pin},
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, Waker},
};
use yog_di::{Arc, ContainerBuilder, Error, Lifetime, ServiceKey, dependency};

struct Dependency;
struct Consumer(Arc<Dependency>);

// The future reports its outcome normally, then its own destructor panics.
struct DropPanicFuture {
    result: Option<Result<(), Error>>,
    _consumer: Arc<Consumer>,
}

impl Future for DropPanicFuture {
    type Output = Result<(), Error>;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Ready(self.result.take().expect("polled only once"))
    }
}

impl Drop for DropPanicFuture {
    fn drop(&mut self) {
        panic!("disposer future drop");
    }
}

fn assert_disposal(
    future: impl Future<Output = Result<(), Error>>,
    expected: &Result<(), Error>,
    calls: &AtomicUsize,
) {
    let mut future = pin!(future);
    assert_eq!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(expected.clone())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

fn verify_disposer_future_drop(lifetime: Lifetime, result: Result<(), Error>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Dependency, _, _>(lifetime, (), |()| Arc::new(Dependency))
        .unwrap();
    builder
        .register::<Consumer, _, _>(lifetime, dependency::<Dependency>(), |dep| {
            Arc::new(Consumer(dep))
        })
        .unwrap();
    let mut failures = Vec::new();
    if let Err(failure) = &result {
        failures.push((ServiceKey::of::<Consumer>(), failure.clone()));
    }
    failures.push((
        ServiceKey::of::<Consumer>(),
        Error::disposer::<Consumer>("disposer future drop"),
    ));
    let expected = Err(Error::DisposalFailed(failures));
    builder
        .on_dispose_async::<Consumer, _, _>(move |consumer| {
            assert!(Arc::strong_count(&consumer.0) >= 2);
            DropPanicFuture {
                result: Some(result.clone()),
                _consumer: consumer,
            }
        })
        .unwrap();
    builder
        .on_dispose_async::<Dependency, _, _>({
            let calls = Arc::clone(&calls);
            move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(()) }
            }
        })
        .unwrap();
    let mut root = builder.build().unwrap();
    let mut scope = root.scope();
    scope.resolve::<Consumer>().unwrap();
    if lifetime == Lifetime::Singleton {
        drop(scope);
        for _ in 0..2 {
            assert_disposal(root.dispose_async(), &expected, &calls);
        }
    } else {
        for _ in 0..2 {
            assert_disposal(scope.dispose_async(), &expected, &calls);
        }
    }
}

#[test]
fn completed_future_drop_panic_does_not_skip_dependency() {
    verify_disposer_future_drop(Lifetime::Scoped, Ok(()));
}

#[test]
fn failed_future_drop_panic_preserves_both_failures_and_dependency() {
    verify_disposer_future_drop(
        Lifetime::Scoped,
        Err(Error::disposer::<Consumer>("original failure")),
    );
}

#[test]
fn singleton_disposal_preserves_both_failures_and_dependency() {
    verify_disposer_future_drop(
        Lifetime::Singleton,
        Err(Error::disposer::<Consumer>("original failure")),
    );
}

struct ImplicitDrop(Arc<Dependency>);

impl Drop for ImplicitDrop {
    fn drop(&mut self) {
        assert!(Arc::strong_count(&self.0) >= 2);
        panic!("cached service drop");
    }
}

#[test]
fn explicit_scope_disposal_drains_dependencies_after_plain_drop_panic() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Dependency, _, _>(Lifetime::Scoped, (), |()| Arc::new(Dependency))
        .unwrap();
    builder
        .register::<ImplicitDrop, _, _>(Lifetime::Scoped, dependency::<Dependency>(), |dep| {
            Arc::new(ImplicitDrop(dep))
        })
        .unwrap();
    builder
        .on_dispose_async::<Dependency, _, _>({
            let calls = Arc::clone(&calls);
            move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(()) }
            }
        })
        .unwrap();
    let mut scope = builder.build().unwrap().scope();
    scope.resolve::<ImplicitDrop>().unwrap();
    let expected = Err(Error::DisposalFailed(vec![(
        ServiceKey::of::<ImplicitDrop>(),
        Error::disposer::<ImplicitDrop>("cached service drop"),
    )]));
    for _ in 0..2 {
        assert_disposal(scope.dispose_async(), &expected, &calls);
    }
}

type DropOrder = Arc<std::sync::Mutex<Vec<&'static str>>>;

struct LeafOrder(DropOrder);
struct MiddleOrder(DropOrder);
struct TopOrder(DropOrder);

impl Drop for LeafOrder {
    fn drop(&mut self) {
        self.0.lock().unwrap().push("leaf");
    }
}
impl Drop for MiddleOrder {
    fn drop(&mut self) {
        self.0.lock().unwrap().push("middle");
    }
}
impl Drop for TopOrder {
    fn drop(&mut self) {
        self.0.lock().unwrap().push("top");
        panic!("top drop");
    }
}

fn verify_implicit_drop_order(lifetime: Lifetime, outer_panic: bool) {
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    let trace = Arc::clone(&order);
    builder
        .register::<LeafOrder, _, _>(lifetime, (), move |()| {
            Arc::new(LeafOrder(Arc::clone(&trace)))
        })
        .unwrap();
    let trace = Arc::clone(&order);
    builder
        .register::<MiddleOrder, _, _>(lifetime, dependency::<LeafOrder>(), move |_| {
            Arc::new(MiddleOrder(Arc::clone(&trace)))
        })
        .unwrap();
    let trace = Arc::clone(&order);
    builder
        .register::<TopOrder, _, _>(lifetime, dependency::<MiddleOrder>(), move |_| {
            Arc::new(TopOrder(Arc::clone(&trace)))
        })
        .unwrap();
    let root = builder.build().unwrap();
    let scope = root.scope();
    scope.resolve::<TopOrder>().unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if outer_panic {
            panic!("outer panic");
        }
        drop(scope);
        if lifetime == Lifetime::Singleton {
            drop(root);
        }
    }));
    let payload = result.expect_err("the original drop panic must remain observable");
    let expected = if outer_panic {
        "outer panic"
    } else {
        "top drop"
    };
    assert_eq!(payload.downcast_ref::<&str>(), Some(&expected));
    assert_eq!(*order.lock().unwrap(), ["top", "middle", "leaf"]);
}

#[test]
fn implicit_scoped_drop_panic_keeps_reverse_dependency_order() {
    verify_implicit_drop_order(Lifetime::Scoped, false);
}

#[test]
fn implicit_singleton_drop_panic_keeps_reverse_dependency_order() {
    verify_implicit_drop_order(Lifetime::Singleton, false);
}

#[test]
fn implicit_drop_during_unwind_preserves_outer_panic_and_order() {
    verify_implicit_drop_order(Lifetime::Scoped, true);
    verify_implicit_drop_order(Lifetime::Singleton, true);
}

struct PendingTop(DropOrder);
struct AbandonedDisposer(Arc<PendingTop>);

impl Future for AbandonedDisposer {
    type Output = Result<(), Error>;

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}

impl Drop for AbandonedDisposer {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().push("pending disposer");
        panic!("abandoned disposer");
    }
}

fn verify_abandoned_disposer(lifetime: Lifetime) {
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut builder = ContainerBuilder::new();
    let trace = Arc::clone(&order);
    builder
        .register::<LeafOrder, _, _>(lifetime, (), move |()| {
            Arc::new(LeafOrder(Arc::clone(&trace)))
        })
        .unwrap();
    let trace = Arc::clone(&order);
    builder
        .register::<MiddleOrder, _, _>(lifetime, dependency::<LeafOrder>(), move |_| {
            Arc::new(MiddleOrder(Arc::clone(&trace)))
        })
        .unwrap();
    let trace = Arc::clone(&order);
    builder
        .register::<PendingTop, _, _>(lifetime, dependency::<MiddleOrder>(), move |_| {
            Arc::new(PendingTop(Arc::clone(&trace)))
        })
        .unwrap();
    builder
        .on_dispose_async::<PendingTop, _, _>(AbandonedDisposer)
        .unwrap();
    let mut root = builder.build().unwrap();
    let mut scope = root.scope();
    scope.resolve::<PendingTop>().unwrap();
    let result = if lifetime == Lifetime::Singleton {
        drop(scope);
        {
            let mut pending = pin!(root.dispose_async());
            assert!(
                pending
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(root)))
    } else {
        {
            let mut pending = pin!(scope.dispose_async());
            assert!(
                pending
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(scope)))
    };
    let panic = result.expect_err("the abandoned disposer panic remains observable");
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"abandoned disposer"));
    assert_eq!(
        *order.lock().unwrap(),
        ["pending disposer", "middle", "leaf"]
    );
}

#[test]
fn abandoned_disposer_panic_drains_scoped_and_singleton_dependencies() {
    verify_abandoned_disposer(Lifetime::Scoped);
    verify_abandoned_disposer(Lifetime::Singleton);
}

struct PayloadWithPanickingDrop(Arc<AtomicUsize>);

impl Drop for PayloadWithPanickingDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("panic payload destructor");
    }
}

struct PayloadPanicFuture {
    drops: Arc<AtomicUsize>,
    panic_on_poll: bool,
}

impl Future for PayloadPanicFuture {
    type Output = Result<(), Error>;

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        if self.panic_on_poll {
            std::panic::panic_any(PayloadWithPanickingDrop(Arc::clone(&self.drops)));
        }
        Poll::Ready(Ok(()))
    }
}

impl Drop for PayloadPanicFuture {
    fn drop(&mut self) {
        if !self.panic_on_poll {
            std::panic::panic_any(PayloadWithPanickingDrop(Arc::clone(&self.drops)));
        }
    }
}

#[test]
fn explicit_disposal_contains_panic_payload_destructors_at_each_future_boundary() {
    for lifetime in [Lifetime::Scoped, Lifetime::Singleton] {
        for phase in ["construct", "poll", "drop"] {
            let calls = Arc::new(AtomicUsize::new(0));
            let drops = Arc::new(AtomicUsize::new(0));
            let mut builder = ContainerBuilder::new();
            builder
                .register::<Dependency, _, _>(lifetime, (), |()| Arc::new(Dependency))
                .unwrap();
            builder
                .register::<Consumer, _, _>(lifetime, dependency::<Dependency>(), |dep| {
                    Arc::new(Consumer(dep))
                })
                .unwrap();
            builder
                .on_dispose_async::<Consumer, _, _>({
                    let drops = Arc::clone(&drops);
                    move |consumer| {
                        assert!(Arc::strong_count(&consumer.0) >= 2);
                        if phase == "construct" {
                            std::panic::panic_any(PayloadWithPanickingDrop(Arc::clone(&drops)));
                        }
                        PayloadPanicFuture {
                            drops: Arc::clone(&drops),
                            panic_on_poll: phase == "poll",
                        }
                    }
                })
                .unwrap();
            builder
                .on_dispose_async::<Dependency, _, _>({
                    let calls = Arc::clone(&calls);
                    move |_| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        async { Ok(()) }
                    }
                })
                .unwrap();
            let mut root = builder.build().unwrap();
            let mut scope = root.scope();
            scope.resolve::<Consumer>().unwrap();
            let expected = Err(Error::DisposalFailed(vec![(
                ServiceKey::of::<Consumer>(),
                Error::disposer::<Consumer>("non-string panic payload"),
            )]));
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if lifetime == Lifetime::Singleton {
                    drop(scope);
                    for _ in 0..2 {
                        assert_disposal(root.dispose_async(), &expected, &calls);
                    }
                } else {
                    for _ in 0..2 {
                        assert_disposal(scope.dispose_async(), &expected, &calls);
                    }
                }
            }));
            assert!(
                outcome.is_ok(),
                "{lifetime:?} {phase}: cleanup leaked a panic"
            );
            assert_eq!(drops.load(Ordering::SeqCst), 1);
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }
    }
}

struct PayloadDropOrder(DropOrder, Arc<AtomicUsize>);

impl Drop for PayloadDropOrder {
    fn drop(&mut self) {
        self.0.lock().unwrap().push("payload");
        std::panic::panic_any(PayloadWithPanickingDrop(Arc::clone(&self.1)));
    }
}

#[test]
fn implicit_disposal_preserves_first_panic_and_drains_later_slots() {
    for lifetime in [Lifetime::Scoped, Lifetime::Singleton] {
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let drops = Arc::new(AtomicUsize::new(0));
        let mut builder = ContainerBuilder::new();
        let trace = Arc::clone(&order);
        builder
            .register::<LeafOrder, _, _>(lifetime, (), move |()| {
                Arc::new(LeafOrder(Arc::clone(&trace)))
            })
            .unwrap();
        let trace = Arc::clone(&order);
        let payload = Arc::clone(&drops);
        builder
            .register::<PayloadDropOrder, _, _>(lifetime, dependency::<LeafOrder>(), move |_| {
                Arc::new(PayloadDropOrder(Arc::clone(&trace), Arc::clone(&payload)))
            })
            .unwrap();
        let trace = Arc::clone(&order);
        builder
            .register::<TopOrder, _, _>(lifetime, dependency::<PayloadDropOrder>(), move |_| {
                Arc::new(TopOrder(Arc::clone(&trace)))
            })
            .unwrap();
        let root = builder.build().unwrap();
        let scope = root.scope();
        scope.resolve::<TopOrder>().unwrap();
        let result = if lifetime == Lifetime::Singleton {
            drop(scope);
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(root)))
        } else {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(scope)))
        };
        let payload = result.expect_err("the first cached drop panic remains observable");
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"top drop"));
        assert_eq!(*order.lock().unwrap(), ["top", "payload", "leaf"]);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn explicit_cached_value_drop_with_panicking_payload_drains_leaf() {
    for lifetime in [Lifetime::Scoped, Lifetime::Singleton] {
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let drops = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let mut builder = ContainerBuilder::new();
        let trace = Arc::clone(&order);
        builder
            .register::<LeafOrder, _, _>(lifetime, (), move |()| {
                Arc::new(LeafOrder(Arc::clone(&trace)))
            })
            .unwrap();
        let trace = Arc::clone(&order);
        let payload = Arc::clone(&drops);
        builder
            .register::<PayloadDropOrder, _, _>(lifetime, dependency::<LeafOrder>(), move |_| {
                Arc::new(PayloadDropOrder(Arc::clone(&trace), Arc::clone(&payload)))
            })
            .unwrap();
        builder
            .on_dispose_async::<LeafOrder, _, _>({
                let calls = Arc::clone(&calls);
                move |_| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async { Ok(()) }
                }
            })
            .unwrap();
        let mut root = builder.build().unwrap();
        let mut scope = root.scope();
        scope.resolve::<PayloadDropOrder>().unwrap();
        let expected = Err(Error::DisposalFailed(vec![(
            ServiceKey::of::<PayloadDropOrder>(),
            Error::disposer::<PayloadDropOrder>("non-string panic payload"),
        )]));
        if lifetime == Lifetime::Singleton {
            drop(scope);
            for _ in 0..2 {
                assert_disposal(root.dispose_async(), &expected, &calls);
            }
        } else {
            for _ in 0..2 {
                assert_disposal(scope.dispose_async(), &expected, &calls);
            }
        }
        assert_eq!(*order.lock().unwrap(), ["payload", "leaf"]);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn implicit_disposal_during_outer_unwind_suppresses_panicking_payload() {
    for lifetime in [Lifetime::Scoped, Lifetime::Singleton] {
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let drops = Arc::new(AtomicUsize::new(0));
        let mut builder = ContainerBuilder::new();
        let trace = Arc::clone(&order);
        builder
            .register::<LeafOrder, _, _>(lifetime, (), move |()| {
                Arc::new(LeafOrder(Arc::clone(&trace)))
            })
            .unwrap();
        let trace = Arc::clone(&order);
        let payload = Arc::clone(&drops);
        builder
            .register::<PayloadDropOrder, _, _>(lifetime, dependency::<LeafOrder>(), move |_| {
                Arc::new(PayloadDropOrder(Arc::clone(&trace), Arc::clone(&payload)))
            })
            .unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let root = builder.build().unwrap();
            let scope = root.scope();
            scope.resolve::<PayloadDropOrder>().unwrap();
            panic!("outer unwind");
        }));
        let original = result.expect_err("the outer panic remains observable");
        assert_eq!(original.downcast_ref::<&str>(), Some(&"outer unwind"));
        assert_eq!(*order.lock().unwrap(), ["payload", "leaf"]);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
}
