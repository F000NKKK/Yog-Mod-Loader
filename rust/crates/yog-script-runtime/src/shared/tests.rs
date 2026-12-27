use std::{hint::black_box, time::Instant};

use super::*;

#[test]
#[ignore = "local release-mode microbenchmark"]
fn duplicate_completion_admission_benchmark() {
    let shared = Shared::<i32>::pending();
    assert!(shared.complete_value(0));
    const CALLS: usize = 1 << 20;
    let sample = |old: bool| {
        let start = Instant::now();
        for value in 0..CALLS {
            let item = black_box(value as i32);
            let accepted = if old {
                shared.complete(Ok(Arc::new(item)))
            } else {
                shared.complete_value(item)
            };
            assert!(!black_box(accepted));
        }
        start.elapsed().as_secs_f64() * 1e9 / CALLS as f64
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    for _ in 0..9 {
        before.push(sample(true));
        after.push(sample(false));
        after.push(sample(false));
        before.push(sample(true));
    }
    before.sort_by(f64::total_cmp);
    after.sort_by(f64::total_cmp);
    eprintln!(
        "duplicate scalar completion, ns/op: old p50 {:.3}; new p50 {:.3}; samples {before:?} {after:?}",
        before[9], after[9]
    );
}

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    task::{RawWaker, RawWakerVTable, Wake},
};
use yog_sync::Weak;

struct ObserverProbe {
    shared: Weak<Shared<i32>>,
    unlocked: AtomicBool,
    clones: AtomicUsize,
    drops: AtomicUsize,
    complete_on_clone: AtomicBool,
}

impl ObserverProbe {
    fn new(shared: &Arc<Shared<i32>>) -> Arc<Self> {
        Arc::new(Self {
            shared: Arc::downgrade(shared),
            unlocked: AtomicBool::new(true),
            clones: AtomicUsize::new(0),
            drops: AtomicUsize::new(0),
            complete_on_clone: AtomicBool::new(false),
        })
    }

    fn observe(&self) {
        if let Some(shared) = self.shared.upgrade()
            && shared.state.try_lock().is_none()
        {
            self.unlocked.store(false, Ordering::SeqCst);
        }
    }

    fn waker(self: &Arc<Self>) -> Waker {
        let data = Arc::into_raw(Arc::clone(self)).cast();
        // SAFETY: each vtable callback maintains exactly one Arc per raw waker.
        unsafe { Waker::new(data, &PROBE_VTABLE) }
    }
}

static PROBE_VTABLE: RawWakerVTable =
    RawWakerVTable::new(probe_clone, probe_wake, probe_wake_ref, probe_drop);

unsafe fn probe_clone(data: *const ()) -> RawWaker {
    let ptr = data.cast::<ObserverProbe>();
    // SAFETY: the live raw waker owns one strong reference.
    let probe = unsafe { &*ptr };
    probe.observe();
    probe.clones.fetch_add(1, Ordering::SeqCst);
    if probe.complete_on_clone.swap(false, Ordering::SeqCst)
        && let Some(shared) = probe.shared.upgrade()
    {
        assert!(shared.complete_value(73));
    }
    // SAFETY: the original reference remains live; the clone owns a new one.
    unsafe { Arc::increment_strong_count(ptr) };
    RawWaker::new(data, &PROBE_VTABLE)
}

unsafe fn probe_wake(data: *const ()) {
    // SAFETY: wake consumes exactly the reference owned by this raw waker.
    let probe = unsafe { Arc::from_raw(data.cast::<ObserverProbe>()) };
    probe.observe();
}

unsafe fn probe_wake_ref(data: *const ()) {
    // SAFETY: wake_by_ref borrows the live strong reference.
    let probe = unsafe { &*data.cast::<ObserverProbe>() };
    probe.observe();
}

unsafe fn probe_drop(data: *const ()) {
    // SAFETY: drop consumes one strong reference.
    let probe = unsafe { Arc::from_raw(data.cast::<ObserverProbe>()) };
    probe.observe();
    probe.drops.fetch_add(1, Ordering::SeqCst);
}

#[test]
fn task_observer_clone_replacement_and_unregister_are_outside_lock() {
    let shared = Arc::new(Shared::<i32>::pending());
    let first = ObserverProbe::new(&shared);
    let second = ObserverProbe::new(&shared);
    let a = first.waker();
    let b = second.waker();
    let mut registration = None;
    for _ in 0..3 {
        assert!(
            shared
                .poll(&mut registration, &Context::from_waker(&a))
                .is_pending()
        );
    }
    assert_eq!(first.clones.load(Ordering::SeqCst), 1);
    assert!(
        first.unlocked.load(Ordering::SeqCst),
        "waker clone under task lock"
    );
    assert!(
        shared
            .poll(&mut registration, &Context::from_waker(&b))
            .is_pending()
    );
    assert_eq!(first.drops.load(Ordering::SeqCst), 1);
    assert!(
        first.unlocked.load(Ordering::SeqCst),
        "waker replacement under task lock"
    );
    shared.unregister(&mut registration);
    assert_eq!(second.drops.load(Ordering::SeqCst), 1);
    assert!(
        second.unlocked.load(Ordering::SeqCst),
        "waker unregister under task lock"
    );
    assert_eq!(shared.observer_count(), 0);
}

struct PanickingWake;
impl Wake for PanickingWake {
    fn wake(self: Arc<Self>) {
        panic!("executor wake failed");
    }
}
#[derive(Default)]
struct CountWake(AtomicUsize);
impl Wake for CountWake {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn panicking_task_observer_does_not_strand_healthy_waiters() {
    let shared = Shared::<i32>::pending();
    let bad = Waker::from(Arc::new(PanickingWake));
    let live = Arc::new(CountWake::default());
    let good = Waker::from(Arc::clone(&live));
    let (mut first, mut second) = (None, None);
    assert!(
        shared
            .poll(&mut first, &Context::from_waker(&bad))
            .is_pending()
    );
    assert!(
        shared
            .poll(&mut second, &Context::from_waker(&good))
            .is_pending()
    );
    let panic = catch_unwind(AssertUnwindSafe(|| shared.complete_value(42))).unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"executor wake failed"));
    assert_eq!(live.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        shared.poll(&mut second, &Context::from_waker(&good)),
        Poll::Ready(Ok(Arc::new(42)))
    );
}

#[test]
fn task_completion_during_waker_clone_returns_ready_without_registration() {
    let shared = Arc::new(Shared::<i32>::pending());
    let probe = ObserverProbe::new(&shared);
    probe.complete_on_clone.store(true, Ordering::SeqCst);
    let waker = probe.waker();
    let mut registration = None;
    assert_eq!(
        shared.poll(&mut registration, &Context::from_waker(&waker)),
        Poll::Ready(Ok(Arc::new(73)))
    );
    assert_eq!(registration, None);
    assert_eq!(shared.observer_count(), 0);
    assert_eq!(probe.clones.load(Ordering::SeqCst), 1);
    assert_eq!(probe.drops.load(Ordering::SeqCst), 1);
    assert!(probe.unlocked.load(Ordering::SeqCst));
}

#[test]
fn abandoned_task_during_outer_unwind_preserves_producer_panic() {
    use std::{future::Future, pin::pin};
    let source = crate::TaskCompletionSource::<i32>::new();
    let task = source.task();
    let bad = Waker::from(Arc::new(PanickingWake));
    let live = Arc::new(CountWake::default());
    let good = Waker::from(Arc::clone(&live));
    let mut observer = pin!(task.observe());
    let mut healthy = pin!(task.observe());
    assert!(
        observer
            .as_mut()
            .poll(&mut Context::from_waker(&bad))
            .is_pending()
    );
    assert!(
        healthy
            .as_mut()
            .poll(&mut Context::from_waker(&good))
            .is_pending()
    );
    let panic = catch_unwind(AssertUnwindSafe(move || {
        let _owned = source;
        panic!("producer panic");
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"producer panic"));
    assert_eq!(live.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        healthy.as_mut().poll(&mut Context::from_waker(&good)),
        Poll::Ready(Err(TaskError::Abandoned))
    );
}

#[test]
fn status_observation_does_not_wait_for_payload_lock() {
    use std::{sync::mpsc, thread, time::Duration};

    let shared = Arc::new(Shared::<i32>::pending());
    for (outcome, expected) in [
        (None, TaskStatus::Pending),
        (Some(7), TaskStatus::Succeeded),
    ] {
        if let Some(value) = outcome {
            assert!(shared.complete_value(value));
        }
        let lock = shared.state.lock();
        let other = Arc::clone(&shared);
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || tx.send(other.status()).unwrap());
        let observed = rx.recv_timeout(Duration::from_secs(2));
        drop(lock);
        worker.join().unwrap();
        assert_eq!(observed.unwrap(), expected);
    }
}

#[test]
fn atomic_status_tracks_the_first_terminal_outcome_on_all_threads() {
    use std::{sync::Barrier, thread};

    for run in 0..96 {
        let shared = Arc::new(Shared::<i32>::pending());
        let terminal = match run % 4 {
            0 => Ok(Arc::new(run)),
            1 => Err(TaskError::Cancelled),
            2 => Err(TaskError::Abandoned),
            _ => Err(TaskError::fault("terminal fault")),
        };
        let expected = TaskStatus::outcome(&terminal);
        let barrier = Barrier::new(5);
        let observed = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..4 {
                let shared = &shared;
                let barrier = &barrier;
                let terminal = &terminal;
                let observed = &observed;
                scope.spawn(move || {
                    assert_eq!(shared.status(), TaskStatus::Pending);
                    barrier.wait();
                    let deadline = Instant::now() + std::time::Duration::from_secs(2);
                    loop {
                        let status = shared.status();
                        if status != TaskStatus::Pending {
                            assert_eq!(status, expected);
                            assert_eq!(shared.result().as_ref(), Some(terminal));
                            assert_eq!(shared.status(), expected);
                            observed.fetch_add(1, Ordering::Relaxed);
                            break;
                        }
                        assert!(Instant::now() < deadline, "status publication timed out");
                        thread::yield_now();
                    }
                });
            }
            barrier.wait();
            assert!(shared.complete(terminal.clone()));
            assert!(!shared.complete_value(-1));
            assert!(!shared.complete_fault("losing fault"));
        });
        assert_eq!(observed.load(Ordering::Relaxed), 4);
        assert_eq!(shared.status(), expected);
        assert_eq!(shared.result(), Some(terminal));
    }
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn task_status_observation_benchmark() {
    const CALLS: usize = 1 << 20;
    for (name, terminal) in [("pending", None), ("settled", Some(42))] {
        let shared = Shared::<i32>::pending();
        if let Some(value) = terminal {
            assert!(shared.complete_value(value));
        }
        let sample = |old: bool| {
            let start = Instant::now();
            let mut checksum = 0usize;
            for _ in 0..CALLS {
                let shared = black_box(&shared);
                let status = if old {
                    match &*shared.state.lock() {
                        State::Pending(_) | State::Joined(_) => TaskStatus::Pending,
                        State::Complete(outcome) => TaskStatus::outcome(outcome),
                    }
                } else {
                    shared.status()
                };
                checksum += black_box(status) as usize;
            }
            assert_eq!(checksum, shared.status() as usize * CALLS);
            start.elapsed().as_secs_f64() * 1e9 / CALLS as f64
        };
        let mut old = Vec::new();
        let mut new = Vec::new();
        for _ in 0..7 {
            old.push(sample(true));
            new.push(sample(false));
            new.push(sample(false));
            old.push(sample(true));
        }
        old.sort_by(f64::total_cmp);
        new.sort_by(f64::total_cmp);
        eprintln!(
            "{name} status ns/op: old p50 {:.3}; new p50 {:.3}; samples {old:?} {new:?}",
            old[7], new[7]
        );
    }
}
