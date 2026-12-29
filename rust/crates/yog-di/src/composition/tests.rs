use std::{
    future::{Future, poll_fn},
    pin::pin,
    task::{Context, Poll, Waker},
};

use crate::{Arc, ContainerBuilder, Error, Lifetime, ServiceKey, dependency};
use yog_sync::Mutex;

use super::CompositionRoot;

struct Clock;
struct Application(Arc<Clock>);

fn builder() -> ContainerBuilder {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Clock, _, _>(Lifetime::Singleton, (), |()| Arc::new(Clock))
        .unwrap()
        .register::<Application, _, _>(Lifetime::Scoped, dependency::<Clock>(), |clock| {
            Arc::new(Application(clock))
        })
        .unwrap();
    builder
}

fn ready<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("expected immediate completion"),
    }
}

#[test]
fn independent_roots_own_their_application_scope() {
    let first = CompositionRoot::build(builder()).unwrap();
    let second = CompositionRoot::build(builder()).unwrap();
    let app = first.scope().unwrap().resolve::<Application>().unwrap();
    assert!(Arc::ptr_eq(
        &app,
        &first.scope().unwrap().resolve().unwrap()
    ));
    assert!(Arc::ptr_eq(
        &app.0,
        &first.scope().unwrap().resolve().unwrap()
    ));
    let other = second.scope().unwrap().resolve::<Application>().unwrap();
    assert!(!Arc::ptr_eq(&app, &other));
    assert!(!Arc::ptr_eq(&app.0, &other.0));
}

#[test]
fn rejects_incomplete_graph_before_registration() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Application, _, _>(Lifetime::Scoped, dependency::<Clock>(), |_| {
            panic!("must validate before activation")
        })
        .unwrap();
    assert!(matches!(
        CompositionRoot::build(builder),
        Err(Error::MissingService { .. })
    ));
}

#[test]
fn shuts_down_both_lifetimes_even_if_disposers_fail() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut builder = builder();
    let scoped = Arc::clone(&order);
    builder
        .on_dispose_async::<Application, _, _>(move |_| {
            let scoped = Arc::clone(&scoped);
            async move {
                scoped.lock().push("scope");
                Err(Error::disposer::<Application>("scope failed"))
            }
        })
        .unwrap();
    let singleton = Arc::clone(&order);
    builder
        .on_dispose_async::<Clock, _, _>(move |_| {
            let singleton = Arc::clone(&singleton);
            async move {
                singleton.lock().push("root");
                Err(Error::disposer::<Clock>("root failed"))
            }
        })
        .unwrap();
    let mut root = CompositionRoot::build(builder).unwrap();
    root.scope().unwrap().resolve::<Application>().unwrap();
    let expected = Err(Error::DisposalFailed(vec![
        (
            ServiceKey::of::<Application>(),
            Error::disposer::<Application>("scope failed"),
        ),
        (
            ServiceKey::of::<Clock>(),
            Error::disposer::<Clock>("root failed"),
        ),
    ]));
    assert_eq!(ready(root.dispose_async()), expected);
    assert_eq!(ready(root.dispose_async()), expected);
    assert_eq!(*order.lock(), ["scope", "root"]);
    assert!(matches!(root.scope(), Err(Error::ScopeDisposed)));
}

#[test]
fn cancelled_wait_resumes_the_same_disposer_and_closes_admission() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut builder = builder();
    let scoped = Arc::clone(&order);
    builder
        .on_dispose_async::<Application, _, _>(move |_| {
            let scoped = Arc::clone(&scoped);
            async move {
                scoped.lock().push("start");
                let mut first = true;
                poll_fn(|cx| {
                    if std::mem::take(&mut first) {
                        cx.waker().wake_by_ref();
                        Poll::Pending
                    } else {
                        Poll::Ready(())
                    }
                })
                .await;
                scoped.lock().push("finish");
                Ok(())
            }
        })
        .unwrap();
    let singleton = Arc::clone(&order);
    builder
        .on_dispose_async::<Clock, _, _>(move |_| {
            let singleton = Arc::clone(&singleton);
            async move {
                singleton.lock().push("root");
                Ok(())
            }
        })
        .unwrap();
    let mut root = CompositionRoot::build(builder).unwrap();
    root.scope().unwrap().resolve::<Application>().unwrap();
    {
        let mut first = pin!(root.dispose_async());
        assert_eq!(
            first.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        );
    }
    assert!(matches!(root.scope(), Err(Error::ScopeDisposed)));
    assert_eq!(*order.lock(), ["start"]);
    assert_eq!(ready(root.dispose_async()), Ok(()));
    assert_eq!(ready(root.dispose_async()), Ok(()));
    assert_eq!(*order.lock(), ["start", "finish", "root"]);
}

#[test]
fn scoped_failure_survives_a_cancelled_singleton_disposal() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut builder = builder();
    let scoped = Arc::clone(&calls);
    builder
        .on_dispose_async::<Application, _, _>(move |_| {
            let scoped = Arc::clone(&scoped);
            async move {
                scoped.lock().push("scope");
                Err(Error::disposer::<Application>("scope failed"))
            }
        })
        .unwrap();
    let singleton = Arc::clone(&calls);
    builder
        .on_dispose_async::<Clock, _, _>(move |_| {
            let singleton = Arc::clone(&singleton);
            async move {
                singleton.lock().push("root start");
                let mut first = true;
                poll_fn(|cx| {
                    if std::mem::take(&mut first) {
                        cx.waker().wake_by_ref();
                        Poll::Pending
                    } else {
                        Poll::Ready(())
                    }
                })
                .await;
                singleton.lock().push("root finish");
                Err(Error::disposer::<Clock>("root failed"))
            }
        })
        .unwrap();
    let mut root = CompositionRoot::build(builder).unwrap();
    root.scope().unwrap().resolve::<Application>().unwrap();
    {
        let mut first = pin!(root.dispose_async());
        assert_eq!(
            first.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        );
    }
    assert!(matches!(root.scope(), Err(Error::ScopeDisposed)));
    assert_eq!(*calls.lock(), ["scope", "root start"]);
    assert_eq!(
        ready(root.dispose_async()),
        Err(Error::DisposalFailed(vec![
            (
                ServiceKey::of::<Application>(),
                Error::disposer::<Application>("scope failed"),
            ),
            (
                ServiceKey::of::<Clock>(),
                Error::disposer::<Clock>("root failed")
            ),
        ]))
    );
    assert_eq!(*calls.lock(), ["scope", "root start", "root finish"]);
}

#[test]
fn unactivated_services_are_not_constructed_at_shutdown() {
    let mut builder = ContainerBuilder::new();
    builder
        .register::<Clock, _, _>(Lifetime::Singleton, (), |()| panic!("must not activate"))
        .unwrap()
        .on_dispose_async::<Clock, _, _>(|_| async {
            panic!("must not dispose unactivated service")
        })
        .unwrap();
    let mut root = CompositionRoot::build(builder).unwrap();
    assert_eq!(ready(root.dispose_async()), Ok(()));
}
