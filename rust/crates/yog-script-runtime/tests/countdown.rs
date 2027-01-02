use std::{
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

use yog_script_runtime::Countdown;

#[test]
fn shared_completion_and_invalid_counts() {
    assert!(Countdown::new(-1).is_err());
    let zero = Countdown::new(0).unwrap();
    assert!(zero.is_set());
    assert!(zero.wait_async().is_completed_successfully());
    assert!(zero.add_count(1).is_err());
    assert!(zero.signal(1).is_err());
    let countdown = Countdown::new(i32::MAX).unwrap();
    assert!(countdown.add_count(1).is_err());
    assert_eq!(countdown.current_count(), i32::MAX);
    assert!(!countdown.signal(i32::MAX - 2).unwrap());
    assert!(countdown.add_count(-1).is_err());
    assert!(countdown.add_count(0).is_err());
    assert!(countdown.signal(0).is_err());
    assert!(countdown.signal(-1).is_err());
    assert!(countdown.signal(3).is_err());
    let alias = countdown.clone();
    alias.add_count(1).unwrap();
    assert_eq!(countdown.current_count(), 3);
    let first = countdown.wait_async();
    let mut observation = pin!(alias.await_set());
    let mut context = Context::from_waker(Waker::noop());
    assert!(observation.as_mut().poll(&mut context).is_pending());
    assert!(!countdown.signal(2).unwrap());
    assert!(!first.is_completed());
    assert!(alias.signal(1).unwrap());
    assert!(first.is_completed_successfully());
    assert_eq!(observation.as_mut().poll(&mut context), Poll::Ready(Ok(())));
    assert!(countdown.wait_async().is_completed_successfully());
    assert!(countdown.is_set());
    assert_eq!(countdown.current_count(), 0);
}

#[test]
fn concurrent_signals_complete_exactly_once() {
    let countdown = Countdown::new(32).unwrap();
    let barrier = Barrier::new(32);
    let winners = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for _ in 0..32 {
            threads.spawn(|| {
                barrier.wait();
                if countdown.signal(1).unwrap() {
                    winners.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    assert_eq!(winners.load(Ordering::Relaxed), 1);
    assert_eq!(countdown.current_count(), 0);
    assert!(countdown.wait_async().is_completed_successfully());
}

struct Reenter(Countdown);
impl Wake for Reenter {
    fn wake(self: Arc<Self>) {
        assert_eq!(self.0.current_count(), 0);
        assert!(self.0.is_set());
        assert!(self.0.add_count(1).is_err());
        panic!("reentrant observer");
    }
}

#[test]
fn reentrant_waker_does_not_hold_count_lock_or_strand_completion() {
    let countdown = Countdown::new(1).unwrap();
    let task = countdown.wait_async();
    let waker = Waker::from(Arc::new(Reenter(countdown.clone())));
    let mut context = Context::from_waker(&waker);
    let mut observation = pin!(task.observe());
    assert!(observation.as_mut().poll(&mut context).is_pending());
    assert!(catch_unwind(AssertUnwindSafe(|| countdown.signal(1))).is_err());
    assert!(task.is_completed_successfully());
    assert!(countdown.wait_async().is_completed_successfully());
}
