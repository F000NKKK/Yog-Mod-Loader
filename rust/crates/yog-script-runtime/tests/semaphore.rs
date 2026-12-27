use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
    time::{Duration, Instant},
};
use yog_script_runtime::Semaphore;

#[test]
fn eager_fifo_admission_and_repeatable_observation() {
    let gate = Semaphore::new(0, 3).unwrap();
    let first = gate.wait_async();
    let second = gate.wait_async();
    let third = gate.wait_async();
    assert!(!first.is_completed() && !second.is_completed() && !third.is_completed());
    assert_eq!(gate.release(2).unwrap(), 0);
    assert!(first.is_completed_successfully() && second.is_completed_successfully());
    assert!(!third.is_completed());
    assert_eq!(gate.current_count(), 0);
    assert_eq!(gate.release(1).unwrap(), 0);
    assert!(third.is_completed_successfully());
    assert_eq!(gate.release(3).unwrap(), 0);
    let permit = gate.wait_async();
    assert!(permit.result().unwrap().is_ok());
    assert!(permit.result().unwrap().is_ok());
    assert_eq!(gate.current_count(), 2);

    let isolated = Semaphore::new(0, 1).unwrap();
    drop(isolated.wait_async());
    assert_eq!(isolated.release(1).unwrap(), 0);
    assert_eq!(isolated.current_count(), 0);
    let retained = isolated.wait_async();
    drop(isolated);
    assert!(
        !retained.is_completed(),
        "dropping an owner must not invent a completion"
    );
}

#[test]
fn failed_release_and_construction_leave_counts_unchanged() {
    for (initial, maximum) in [(-1, 1), (2, 1), (0, 0), (0, -1)] {
        assert!(Semaphore::new(initial, maximum).is_err());
    }
    let gate = Semaphore::new(i32::MAX - 1, i32::MAX).unwrap();
    for invalid in [0, -1, 2, i32::MAX] {
        assert!(gate.release(invalid).is_err());
        assert_eq!(gate.current_count(), i32::MAX - 1);
    }
    assert_eq!(gate.release(1).unwrap(), i32::MAX - 1);
    assert_eq!(gate.current_count(), i32::MAX);
    let pending = Semaphore::new(0, 1).unwrap();
    let waiter = pending.wait_async();
    assert!(pending.release(2).is_err());
    assert!(!waiter.is_completed());
    pending.release(1).unwrap();
    assert!(waiter.is_completed_successfully());
}

struct Reenter {
    gate: Semaphore,
    wakes: AtomicUsize,
}

impl Wake for Reenter {
    fn wake(self: Arc<Self>) {
        assert_eq!(self.gate.current_count(), 0);
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn completion_can_reenter_without_holding_admission_lock() {
    let gate = Semaphore::new(0, 1).unwrap();
    let pending = gate.wait_async();
    let mut observation = pin!(pending.observe());
    let wake = Arc::new(Reenter {
        gate: gate.clone(),
        wakes: AtomicUsize::new(0),
    });
    let waker = Waker::from(wake.clone());
    let mut context = Context::from_waker(&waker);
    assert!(observation.as_mut().poll(&mut context).is_pending());
    gate.release(1).unwrap();
    assert_eq!(wake.wakes.load(Ordering::SeqCst), 1);
    assert!(matches!(
        observation.as_mut().poll(&mut context),
        Poll::Ready(Ok(_))
    ));
}

#[test]
fn concurrent_waiters_never_exceed_capacity() {
    let gate = Semaphore::new(3, 3).unwrap();
    let barrier = Barrier::new(8);
    let active = AtomicUsize::new(0);
    let maximum = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for _ in 0..8 {
            threads.spawn(|| {
                barrier.wait();
                for _ in 0..256 {
                    let permit = gate.wait_async();
                    let deadline = Instant::now() + Duration::from_secs(8);
                    while !permit.is_completed() {
                        assert!(Instant::now() < deadline, "permit not released");
                        std::thread::yield_now();
                    }
                    assert!(permit.is_completed_successfully());
                    let count = active.fetch_add(1, Ordering::SeqCst) + 1;
                    maximum.fetch_max(count, Ordering::SeqCst);
                    assert!(count <= 3);
                    std::thread::yield_now();
                    active.fetch_sub(1, Ordering::SeqCst);
                    done.fetch_add(1, Ordering::Relaxed);
                    gate.release(1).unwrap();
                }
            });
        }
    });
    assert!(maximum.load(Ordering::SeqCst) <= 3);
    assert_eq!(done.load(Ordering::Relaxed), 2048);
    assert_eq!(gate.current_count(), 3);
}

#[test]
fn direct_acquire_uses_the_same_fifo_and_eager_pending_authority() {
    let gate = Semaphore::new(1, 1).unwrap();
    let mut immediate = pin!(gate.acquire());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(immediate.as_mut().poll(&mut context), Poll::Ready(Ok(())));
    let first = gate.wait_async();
    {
        let mut second = pin!(gate.acquire());
        assert!(second.as_mut().poll(&mut context).is_pending());
        assert_eq!(gate.release(1).unwrap(), 0);
        assert!(first.is_completed_successfully());
        assert!(second.as_mut().poll(&mut context).is_pending());
        // Dropping the direct observer leaves its queued acquire, just as
        // dropping a materialized WaitAsync observer would.
    }
    assert_eq!(gate.release(1).unwrap(), 0);
    assert_eq!(gate.current_count(), 0);
    assert_eq!(gate.release(1).unwrap(), 0);
    assert_eq!(gate.current_count(), 1);
}

#[test]
fn cancellation_removes_only_the_pending_reservation() {
    use yog_script_runtime::{CancellationSource, CancellationToken};

    let gate = Semaphore::new(1, 3).unwrap();
    let pre = CancellationSource::new();
    pre.cancel();
    assert!(gate.wait_async_cancellable(&pre.token()).is_cancelled());
    assert_eq!(gate.current_count(), 1);
    let admitted = CancellationSource::new();
    let ready = gate.wait_async_cancellable(&admitted.token());
    admitted.cancel();
    assert!(ready.is_completed_successfully());
    let first = gate.wait_async();
    let middle = CancellationSource::new();
    let second = gate.wait_async_cancellable(&middle.token());
    let third = gate.wait_async_cancellable(&CancellationToken::none());
    middle.cancel();
    assert!(second.is_cancelled());
    assert!(second.result().unwrap().is_err());
    assert!(second.result().unwrap().is_err());
    gate.release(1).unwrap();
    assert!(first.is_completed_successfully());
    assert!(!third.is_completed());
    gate.release(1).unwrap();
    assert!(third.is_completed_successfully());
    assert_eq!(gate.current_count(), 0);

    let parent = CancellationSource::new();
    let linked = CancellationSource::linked(&[parent.token()]);
    let pending = gate.wait_async_cancellable(&linked.token());
    parent.cancel();
    assert!(pending.is_cancelled());
    gate.release(1).unwrap();
    assert_eq!(gate.current_count(), 1);
}

#[test]
fn cancel_and_release_race_has_one_winner_and_no_lost_permit() {
    use yog_script_runtime::CancellationSource;
    for _ in 0..256 {
        let gate = Semaphore::new(0, 1).unwrap();
        let cancellation = CancellationSource::new();
        let waiting = gate.wait_async_cancellable(&cancellation.token());
        let start = Barrier::new(2);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                start.wait();
                cancellation.cancel();
            });
            threads.spawn(|| {
                start.wait();
                gate.release(1).unwrap();
            });
        });
        if waiting.is_cancelled() {
            assert_eq!(gate.current_count(), 1);
        } else {
            assert!(waiting.is_completed_successfully());
            assert_eq!(gate.current_count(), 0);
            gate.release(1).unwrap();
        }
        assert!(gate.wait_async().is_completed_successfully());
        assert_eq!(gate.current_count(), 0);
    }
}

#[test]
fn direct_cancellation_and_dropped_observer_do_not_consume_a_permit() {
    use yog_script_runtime::CancellationSource;
    let gate = Semaphore::new(0, 1).unwrap();
    let cancellation = CancellationSource::new();
    let token = cancellation.token();
    let mut observation = pin!(gate.acquire_cancellable(&token));
    let mut context = Context::from_waker(Waker::noop());
    assert!(observation.as_mut().poll(&mut context).is_pending());
    cancellation.cancel();
    assert!(matches!(
        observation.as_mut().poll(&mut context),
        Poll::Ready(Err(_))
    ));
    gate.release(1).unwrap();
    assert_eq!(gate.current_count(), 1);
    assert!(gate.wait_async().is_completed_successfully());
    let detached = CancellationSource::new();
    drop(gate.wait_async_cancellable(&detached.token()));
    detached.cancel();
    gate.release(1).unwrap();
    assert_eq!(gate.current_count(), 1);
    let never = CancellationSource::new();
    let isolated = Semaphore::new(0, 1).unwrap();
    let pending = isolated.wait_async_cancellable(&never.token());
    drop(isolated);
    never.cancel();
    assert!(!pending.is_completed());
}

struct PanickingReleaseWake(&'static str);

impl Wake for PanickingReleaseWake {
    fn wake(self: Arc<Self>) {
        panic!("{}", self.0);
    }
}

#[test]
fn bulk_release_completes_every_selected_permit_before_resuming_first_wake_panic() {
    let gate = Semaphore::new(0, 4).unwrap();
    let token_source = yog_script_runtime::CancellationSource::new();
    let first = gate.wait_async();
    let second = gate.wait_async_cancellable(&token_source.token());
    let third = gate.wait_async();
    let fourth = gate.wait_async();

    let mut a = pin!(first.observe());
    let mut b = pin!(second.observe());
    let first_waker = Waker::from(Arc::new(PanickingReleaseWake("first permit observer")));
    let second_waker = Waker::from(Arc::new(PanickingReleaseWake("second permit observer")));
    assert!(
        a.as_mut()
            .poll(&mut Context::from_waker(&first_waker))
            .is_pending()
    );
    assert!(
        b.as_mut()
            .poll(&mut Context::from_waker(&second_waker))
            .is_pending()
    );
    let panic =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gate.release(3))).unwrap_err();
    assert_eq!(
        panic.downcast_ref::<String>().map(String::as_str),
        Some("first permit observer")
    );
    assert!(first.is_completed_successfully());
    assert!(second.is_completed_successfully());
    assert!(third.is_completed_successfully());
    assert!(!fourth.is_completed());
    token_source.cancel();
    assert!(second.is_completed_successfully());
    assert_eq!(gate.current_count(), 0);
    gate.release(1).unwrap();
    assert!(fourth.is_completed_successfully());
    gate.release(4).unwrap();
    assert_eq!(gate.current_count(), 4);
}
