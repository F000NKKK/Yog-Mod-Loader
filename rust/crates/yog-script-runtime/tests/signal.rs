use std::{
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    sync::{Arc, Barrier},
    task::{Context, Poll, Wake, Waker},
};

use yog_script_runtime::{Signal, SignalReset};

#[test]
fn reset_events_share_eager_fifo_or_broadcast_admission() {
    for mode in [SignalReset::Manual, SignalReset::Automatic] {
        let signal = Signal::new(false, mode);
        let alias = signal.clone();
        let first = signal.wait_async();
        let second = alias.wait_async();
        assert!(!first.is_completed() && !second.is_completed());
        alias.set();
        assert!(first.is_completed_successfully());
        assert_eq!(second.is_completed(), mode == SignalReset::Manual);
        assert_eq!(signal.is_set(), mode == SignalReset::Manual);
        signal.set();
        assert!(second.is_completed_successfully());
        signal.reset();
        assert!(!signal.is_set());
        signal.set();
        signal.set();
        assert!(signal.wait_async().is_completed_successfully());
        assert_eq!(signal.is_set(), mode == SignalReset::Manual);
        let next = signal.wait_async();
        assert_eq!(next.is_completed(), mode == SignalReset::Manual);
        signal.reset();
        let pending = signal.wait_async();
        drop(alias);
        drop(signal);
        assert!(!pending.is_completed());
    }
}

#[test]
fn direct_await_and_materialized_wait_share_the_same_queue() {
    let signal = Signal::new(true, SignalReset::Automatic);
    let mut context = Context::from_waker(Waker::noop());
    let mut immediate = pin!(signal.await_set());
    assert_eq!(immediate.as_mut().poll(&mut context), Poll::Ready(Ok(())));
    let first = signal.wait_async();
    {
        let mut second = pin!(signal.await_set());
        assert!(second.as_mut().poll(&mut context).is_pending());
        signal.set();
        assert!(first.is_completed_successfully());
        assert!(second.as_mut().poll(&mut context).is_pending());
    }
    signal.set();
    assert!(!signal.is_set());
    signal.set();
    assert!(signal.is_set());
}

struct Reenter(Signal);

impl Wake for Reenter {
    fn wake(self: Arc<Self>) {
        assert!(self.0.is_set());
        self.0.reset();
        panic!("first callback");
    }
}

#[test]
fn reentrant_panicking_observer_does_not_strand_broadcast() {
    let signal = Signal::new(false, SignalReset::Manual);
    let first = signal.wait_async();
    let second = signal.wait_async();
    let mut observation = pin!(first.observe());
    let waker = Waker::from(Arc::new(Reenter(signal.clone())));
    let mut context = Context::from_waker(&waker);
    assert!(observation.as_mut().poll(&mut context).is_pending());
    assert!(catch_unwind(AssertUnwindSafe(|| signal.set())).is_err());
    assert!(first.is_completed_successfully());
    assert!(second.is_completed_successfully());
    assert!(!signal.is_set());
    assert!(!signal.wait_async().is_completed());
}

#[test]
fn concurrent_set_and_wait_never_lose_the_single_signal() {
    for _ in 0..256 {
        let signal = Signal::new(false, SignalReset::Automatic);
        let barrier = Barrier::new(2);
        let task = std::thread::scope(|threads| {
            threads.spawn(|| {
                barrier.wait();
                signal.set();
            });
            barrier.wait();
            signal.wait_async()
        });
        assert!(task.is_completed_successfully());
        assert!(!signal.is_set());
        assert!(!signal.wait_async().is_completed());
    }
}
