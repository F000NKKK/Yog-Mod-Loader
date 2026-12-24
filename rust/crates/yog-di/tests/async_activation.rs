use std::{
    future::Future,
    pin::{Pin, pin},
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use yog_di::{Arc, ContainerBuilder, Error, Lifetime, ServiceKey, dependency};
use yog_sync::Mutex;

#[derive(Default)]
struct Gate {
    state: Mutex<(bool, Option<Waker>)>,
}

impl Gate {
    fn open(&self) {
        let waker = {
            let mut state = self.state.lock();
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let mut state = self.state.lock();
            if state.0 {
                Poll::Ready(())
            } else {
                state.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}

#[derive(Default)]
struct WakeCount(AtomicUsize);

impl Wake for WakeCount {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn poll<F: Future>(future: Pin<&mut F>, wake: &Arc<WakeCount>) -> Poll<F::Output> {
    let waker = Waker::from(Arc::clone(wake));
    future.poll(&mut Context::from_waker(&waker))
}

fn ready<T>(result: Poll<Result<T, Error>>) -> T {
    match result {
        Poll::Ready(Ok(value)) => value,
        _ => panic!("expected successful activation"),
    }
}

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

struct ThreadWake(thread::Thread);
impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn run<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(value) => return value,
            Poll::Pending => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(!remaining.is_zero(), "async activation timed out");
                thread::park_timeout(remaining);
            }
        }
    }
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
