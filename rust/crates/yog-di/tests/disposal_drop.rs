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
