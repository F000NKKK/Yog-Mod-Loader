use std::{
    sync::mpsc,
    task::{Context, RawWaker, RawWakerVTable, Waker},
    thread,
    time::Duration,
};
use yog_sync::{
    Weak,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use super::*;

struct Probe {
    slot: Weak<AsyncSlot>,
    unlocked: AtomicBool,
    clones: AtomicUsize,
    drops: AtomicUsize,
    wakes: AtomicUsize,
    on_clone: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Probe {
    fn new(slot: &Arc<AsyncSlot>) -> Arc<Self> {
        Arc::new(Self {
            slot: Arc::downgrade(slot),
            unlocked: AtomicBool::new(true),
            clones: AtomicUsize::new(0),
            drops: AtomicUsize::new(0),
            wakes: AtomicUsize::new(0),
            on_clone: Mutex::new(None),
        })
    }

    fn observe(&self) {
        if let Some(slot) = self.slot.upgrade()
            && slot.state.try_lock().is_none()
        {
            self.unlocked.store(false, Ordering::SeqCst);
        }
    }

    fn waker(self: &Arc<Self>) -> Waker {
        let data = Arc::into_raw(Arc::clone(self)).cast();
        // SAFETY: the vtable retains/releases exactly one Arc per raw waker.
        // Probe is Send + Sync and all callbacks may run on any thread.
        unsafe { Waker::new(data, &VTABLE) }
    }
}

static VTABLE: RawWakerVTable =
    RawWakerVTable::new(clone_probe, wake_probe, wake_ref_probe, drop_probe);

unsafe fn clone_probe(data: *const ()) -> RawWaker {
    let p = data.cast::<Probe>();
    // SAFETY: a live raw waker owns an Arc strong reference to this Probe.
    let probe = unsafe { &*p };
    probe.observe();
    probe.clones.fetch_add(1, Ordering::SeqCst);
    let callback = probe.on_clone.lock().take();
    if let Some(callback) = callback {
        callback();
    }
    // SAFETY: the original reference remains live; the cloned waker owns the new one.
    unsafe { Arc::increment_strong_count(p) };
    RawWaker::new(data, &VTABLE)
}

unsafe fn wake_probe(data: *const ()) {
    // SAFETY: wake consumes exactly the strong reference owned by this waker.
    let probe = unsafe { Arc::from_raw(data.cast::<Probe>()) };
    probe.observe();
    probe.wakes.fetch_add(1, Ordering::SeqCst);
}

unsafe fn wake_ref_probe(data: *const ()) {
    // SAFETY: wake_by_ref borrows the live strong reference without consuming it.
    let probe = unsafe { &*data.cast::<Probe>() };
    probe.observe();
    probe.wakes.fetch_add(1, Ordering::SeqCst);
}

unsafe fn drop_probe(data: *const ()) {
    // SAFETY: drop consumes exactly the strong reference owned by this waker.
    let probe = unsafe { Arc::from_raw(data.cast::<Probe>()) };
    probe.observe();
    probe.drops.fetch_add(1, Ordering::SeqCst);
}

fn activate(slot: &AsyncSlot) -> Activation<'_> {
    let mut claim = std::pin::pin!(slot.claim::<u32>());
    match claim.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Claim::Activate(owner)) => owner,
        _ => panic!("expected owner"),
    }
}

#[test]
fn waiter_clone_and_cancel_do_not_invoke_executor_under_slot_lock() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let probe = Probe::new(&slot);
    let waker = probe.waker();
    let mut waiter = Box::pin(slot.claim::<u32>());
    assert!(
        waiter
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    assert!(
        probe.unlocked.load(Ordering::SeqCst),
        "waker clone held slot lock"
    );
    assert_eq!(probe.clones.load(Ordering::SeqCst), 1);
    drop(waiter);
    assert_eq!(probe.drops.load(Ordering::SeqCst), 1);
    assert!(
        probe.unlocked.load(Ordering::SeqCst),
        "waker drop held slot lock"
    );
    drop(owner);
    assert_eq!(probe.wakes.load(Ordering::SeqCst), 0);
}

#[test]
fn cancelled_waiter_retires_executor_waker_after_unlock() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let probe = Probe::new(&slot);
    let waker = probe.waker();
    let mut waiter = Box::pin(slot.claim::<u32>());
    assert!(
        waiter
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    probe.unlocked.store(true, Ordering::SeqCst);
    drop(waiter);
    assert_eq!(probe.drops.load(Ordering::SeqCst), 1);
    assert!(
        probe.unlocked.load(Ordering::SeqCst),
        "waker drop held slot lock"
    );
    drop(owner);
    assert_eq!(probe.wakes.load(Ordering::SeqCst), 0);
}

#[test]
fn waker_replacement_retires_old_waker_outside_lock_and_same_waker_does_not_clone() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let first = Probe::new(&slot);
    let second = Probe::new(&slot);
    let a = first.waker();
    let b = second.waker();
    let mut waiter = Box::pin(slot.claim::<u32>());
    for _ in 0..3 {
        assert!(
            waiter
                .as_mut()
                .poll(&mut Context::from_waker(&a))
                .is_pending()
        );
    }
    assert_eq!(first.clones.load(Ordering::SeqCst), 1);
    first.unlocked.store(true, Ordering::SeqCst);
    assert!(
        waiter
            .as_mut()
            .poll(&mut Context::from_waker(&b))
            .is_pending()
    );
    assert_eq!(first.drops.load(Ordering::SeqCst), 1);
    assert!(first.unlocked.load(Ordering::SeqCst));
    let value: Erased = Arc::new(Arc::new(42_u32));
    owner.publish(Ok(Arc::clone(&value))).unwrap();
    assert_eq!(second.wakes.load(Ordering::SeqCst), 1);
    match waiter.as_mut().poll(&mut Context::from_waker(&b)) {
        Poll::Ready(Claim::Cached(cached)) => assert!(Arc::ptr_eq(
            &cached.unwrap(),
            value.downcast_ref::<Arc<u32>>().unwrap()
        )),
        _ => panic!("expected published value"),
    }
    assert!(second.unlocked.load(Ordering::SeqCst));
    assert_eq!(second.clones.load(Ordering::SeqCst), 1);
}

#[test]
fn publication_during_waker_clone_is_observed_without_lost_wake() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let probe = Probe::new(&slot);
    let waker = probe.waker();
    let value: Erased = Arc::new(Arc::new(73_u32));
    thread::scope(|s| {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let published = Arc::clone(&value);
        s.spawn(move || {
            entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            owner.publish(Ok(published)).unwrap();
            done_tx.send(()).unwrap();
        });
        *probe.on_clone.lock() = Some(Box::new(move || {
            entered_tx.send(()).unwrap();
            assert!(
                done_rx.recv_timeout(Duration::from_secs(5)).is_ok(),
                "publication blocked by executor clone"
            );
        }));
        let mut waiter = Box::pin(slot.claim::<u32>());
        match waiter.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(Claim::Cached(cached)) => assert!(Arc::ptr_eq(
                &cached.unwrap(),
                value.downcast_ref::<Arc<u32>>().unwrap()
            )),
            _ => panic!("the value was published during clone; do not return Pending"),
        }
        assert!(probe.unlocked.load(Ordering::SeqCst));
        assert_eq!(probe.drops.load(Ordering::SeqCst), 1);
        assert_eq!(probe.wakes.load(Ordering::SeqCst), 0);
    });
}

#[test]
fn cancellation_during_waker_clone_transfers_activation_without_stranding_waiter() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let probe = Probe::new(&slot);
    let waker = probe.waker();
    thread::scope(|s| {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        s.spawn(move || {
            entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            drop(owner);
            done_tx.send(()).unwrap();
        });
        *probe.on_clone.lock() = Some(Box::new(move || {
            entered_tx.send(()).unwrap();
            assert!(
                done_rx.recv_timeout(Duration::from_secs(5)).is_ok(),
                "cancellation blocked by executor clone"
            );
        }));
        let mut waiter = Box::pin(slot.claim::<u32>());
        let next = match waiter.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(Claim::Activate(next)) => next,
            _ => panic!("the released slot must be claimed, not left waiting"),
        };
        let value: Erased = Arc::new(Arc::new(91_u32));
        next.publish(Ok(Arc::clone(&value))).unwrap();
        assert!(probe.unlocked.load(Ordering::SeqCst));
        assert_eq!(probe.drops.load(Ordering::SeqCst), 1);
        assert_eq!(probe.wakes.load(Ordering::SeqCst), 0);
        let mut cached = std::pin::pin!(slot.claim::<u32>());
        match cached
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(Claim::Cached(cached)) => assert!(Arc::ptr_eq(
                &cached.unwrap(),
                value.downcast_ref::<Arc<u32>>().unwrap()
            )),
            _ => panic!("expected retry publication"),
        }
    });
}

#[test]
fn uncontended_activation_and_cached_claim_never_clone_executor_waker() {
    let slot = Arc::new(AsyncSlot::default());
    let probe = Probe::new(&slot);
    let waker = probe.waker();
    let mut cx = Context::from_waker(&waker);
    let mut initial = std::pin::pin!(slot.claim::<u32>());
    let owner = match initial.as_mut().poll(&mut cx) {
        Poll::Ready(Claim::Activate(owner)) => owner,
        _ => panic!("expected uncontended claim"),
    };
    let value: Erased = Arc::new(Arc::new(12_u32));
    owner.publish(Ok(Arc::clone(&value))).unwrap();
    let mut cached = std::pin::pin!(slot.claim::<u32>());
    match cached.as_mut().poll(&mut cx) {
        Poll::Ready(Claim::Cached(cached)) => assert!(Arc::ptr_eq(
            &cached.unwrap(),
            value.downcast_ref::<Arc<u32>>().unwrap()
        )),
        _ => panic!("expected cached claim"),
    }
    assert_eq!(probe.clones.load(Ordering::SeqCst), 0);
    assert_eq!(probe.drops.load(Ordering::SeqCst), 0);
    assert_eq!(probe.wakes.load(Ordering::SeqCst), 0);
}

struct PanickingWake;

impl std::task::Wake for PanickingWake {
    fn wake(self: std::sync::Arc<Self>) {
        panic!("executor wake failed");
    }
}

#[test]
fn failed_executor_wake_does_not_strand_later_waiters_on_publish() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let broken = Waker::from(std::sync::Arc::new(PanickingWake));
    let healthy = Probe::new(&slot);
    let waker = healthy.waker();
    let mut first = Box::pin(slot.claim::<u32>());
    let mut second = Box::pin(slot.claim::<u32>());
    assert!(
        first
            .as_mut()
            .poll(&mut Context::from_waker(&broken))
            .is_pending()
    );
    assert!(
        second
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    let value: Erased = Arc::new(Arc::new(17_u32));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        owner.publish(Ok(Arc::clone(&value))).unwrap();
    }));
    assert!(
        result.is_err(),
        "the original executor panic should propagate"
    );
    assert_eq!(healthy.wakes.load(Ordering::SeqCst), 1);
    assert!(healthy.unlocked.load(Ordering::SeqCst));
    match second.as_mut().poll(&mut Context::from_waker(&waker)) {
        Poll::Ready(Claim::Cached(cached)) => assert!(Arc::ptr_eq(
            &cached.unwrap(),
            value.downcast_ref::<Arc<u32>>().unwrap()
        )),
        _ => panic!("a healthy waiter must see the published value"),
    }
}

#[test]
fn failed_executor_wake_does_not_strand_retry_on_cancel() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let broken = Waker::from(std::sync::Arc::new(PanickingWake));
    let healthy = Probe::new(&slot);
    let waker = healthy.waker();
    let mut first = Box::pin(slot.claim::<u32>());
    let mut second = Box::pin(slot.claim::<u32>());
    assert!(
        first
            .as_mut()
            .poll(&mut Context::from_waker(&broken))
            .is_pending()
    );
    assert!(
        second
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(owner)));
    assert!(
        result.is_err(),
        "the original executor panic should propagate"
    );
    assert_eq!(healthy.wakes.load(Ordering::SeqCst), 1);
    assert!(healthy.unlocked.load(Ordering::SeqCst));
    match second.as_mut().poll(&mut Context::from_waker(&waker)) {
        Poll::Ready(Claim::Activate(next)) => {
            let value: Erased = Arc::new(Arc::new(23_u32));
            next.publish(Ok(value)).unwrap();
        }
        _ => panic!("the released activation must be retryable"),
    }
}

#[test]
fn executor_wake_panic_during_activation_unwind_preserves_factory_panic() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let broken = Waker::from(std::sync::Arc::new(PanickingWake));
    let healthy = Probe::new(&slot);
    let waker = healthy.waker();
    let mut first = Box::pin(slot.claim::<u32>());
    let mut second = Box::pin(slot.claim::<u32>());
    assert!(
        first
            .as_mut()
            .poll(&mut Context::from_waker(&broken))
            .is_pending()
    );
    assert!(
        second
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _owner = owner;
        panic!("activation failed");
    }));
    assert_eq!(
        result.unwrap_err().downcast_ref::<&str>(),
        Some(&"activation failed")
    );
    assert_eq!(healthy.wakes.load(Ordering::SeqCst), 1);
    assert!(healthy.unlocked.load(Ordering::SeqCst));
    match second.as_mut().poll(&mut Context::from_waker(&waker)) {
        Poll::Ready(Claim::Activate(next)) => {
            let value: Erased = Arc::new(Arc::new(29_u32));
            next.publish(Ok(value)).unwrap();
        }
        _ => panic!("a factory panic must release activation for retry"),
    }
}

#[test]
fn cached_claim_returns_only_the_typed_owner_and_keeps_mismatch_cached() {
    let slot = AsyncSlot::default();
    let service = Arc::new(73_u32);
    let value: Erased = Arc::new(Arc::clone(&service));
    activate(&slot).publish(Ok(Arc::clone(&value))).unwrap();
    assert_eq!(Arc::strong_count(&value), 2);
    assert_eq!(Arc::strong_count(&service), 2);
    let mut cx = Context::from_waker(Waker::noop());
    let mismatch = std::pin::pin!(slot.claim::<u64>()).as_mut().poll(&mut cx);
    assert!(matches!(mismatch, Poll::Ready(Claim::Cached(None))));
    let mut waiting = std::pin::pin!(slot.claim::<u32>());
    let typed = match waiting.as_mut().poll(&mut cx) {
        Poll::Ready(Claim::Cached(Some(typed))) => typed,
        _ => panic!("expected cached typed handle"),
    };
    assert!(Arc::ptr_eq(&typed, &service));
    assert_eq!(Arc::strong_count(&value), 2);
    assert_eq!(Arc::strong_count(&service), 3);
    drop(typed);
    assert_eq!(Arc::strong_count(&service), 2);
}

struct PanickingPayload(Arc<AtomicUsize>);

impl Drop for PanickingPayload {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("executor payload destructor");
    }
}

struct PayloadWake(Arc<AtomicUsize>);

impl std::task::Wake for PayloadWake {
    fn wake(self: std::sync::Arc<Self>) {
        std::panic::panic_any(PanickingPayload(self.0.clone()));
    }
}

#[test]
fn panicking_discarded_executor_payload_does_not_strand_later_waiters() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let drops = Arc::new(AtomicUsize::new(0));
    let first_waker = Waker::from(std::sync::Arc::new(PanickingWake));
    let second_waker = Waker::from(std::sync::Arc::new(PayloadWake(drops.clone())));
    let healthy = Probe::new(&slot);
    let healthy_waker = healthy.waker();
    let mut first = Box::pin(slot.claim::<u32>());
    let mut second = Box::pin(slot.claim::<u32>());
    let mut third = Box::pin(slot.claim::<u32>());
    assert!(
        first
            .as_mut()
            .poll(&mut Context::from_waker(&first_waker))
            .is_pending()
    );
    assert!(
        second
            .as_mut()
            .poll(&mut Context::from_waker(&second_waker))
            .is_pending()
    );
    assert!(
        third
            .as_mut()
            .poll(&mut Context::from_waker(&healthy_waker))
            .is_pending()
    );

    let service = Arc::new(29_u32);
    let value: Erased = Arc::new(service.clone());
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        owner.publish(Ok(value)).unwrap();
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"executor wake failed"));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(healthy.wakes.load(Ordering::SeqCst), 1);
    assert!(healthy.unlocked.load(Ordering::SeqCst));
    match third
        .as_mut()
        .poll(&mut Context::from_waker(&healthy_waker))
    {
        Poll::Ready(Claim::Cached(cached)) => assert!(Arc::ptr_eq(&cached.unwrap(), &service)),
        _ => panic!("a healthy waiter must see the published service"),
    }
}

#[test]
fn panicking_executor_payload_during_factory_unwind_preserves_factory_panic() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let drops = Arc::new(AtomicUsize::new(0));
    let broken = Waker::from(std::sync::Arc::new(PayloadWake(drops.clone())));
    let healthy = Probe::new(&slot);
    let healthy_waker = healthy.waker();
    let mut first = Box::pin(slot.claim::<u32>());
    let mut second = Box::pin(slot.claim::<u32>());
    assert!(
        first
            .as_mut()
            .poll(&mut Context::from_waker(&broken))
            .is_pending()
    );
    assert!(
        second
            .as_mut()
            .poll(&mut Context::from_waker(&healthy_waker))
            .is_pending()
    );
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _owner = owner;
        panic!("activation failed");
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"activation failed"));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(healthy.wakes.load(Ordering::SeqCst), 1);
    assert!(healthy.unlocked.load(Ordering::SeqCst));
    match second
        .as_mut()
        .poll(&mut Context::from_waker(&healthy_waker))
    {
        Poll::Ready(Claim::Activate(next)) => {
            next.publish(Ok(Arc::new(Arc::new(29_u32)))).unwrap();
        }
        _ => panic!("a failed factory must release the activation"),
    }
}

#[test]
fn successful_activation_releases_peak_waiter_storage_before_waiters_repoll() {
    let slot = Arc::new(AsyncSlot::default());
    let owner = activate(&slot);
    let probe = Probe::new(&slot);
    let waker = probe.waker();
    let mut context = Context::from_waker(&waker);
    let mut waiters: Vec<_> = (0..4096).map(|_| Box::pin(slot.claim::<u32>())).collect();
    for waiter in &mut waiters {
        assert!(waiter.as_mut().poll(&mut context).is_pending());
    }
    waiters.truncate(3);
    assert!(slot.state.lock().waiters.capacity() >= 4096);
    let value: Erased = Arc::new(Arc::new(42_u32));
    owner.publish(Ok(value)).unwrap();
    assert_eq!(probe.wakes.load(Ordering::SeqCst), 3);
    assert_eq!(slot.state.lock().waiters.capacity(), 0);
    // Both repolling and cancellation can still consume their old tokens.
    drop(waiters.pop());
    for waiter in &mut waiters {
        match waiter.as_mut().poll(&mut context) {
            Poll::Ready(Claim::Cached(Some(value))) => assert_eq!(*value, 42),
            _ => panic!("expected cached service"),
        }
    }
    assert!(probe.unlocked.load(Ordering::SeqCst));
}

#[test]
fn successful_retry_discards_waiter_buffer_retained_for_failed_activation() {
    let slot = AsyncSlot::default();
    let owner = activate(&slot);
    let mut context = Context::from_waker(Waker::noop());
    let mut waiters: Vec<_> = (0..4096).map(|_| Box::pin(slot.claim::<u32>())).collect();
    for waiter in &mut waiters {
        assert!(waiter.as_mut().poll(&mut context).is_pending());
    }
    drop(waiters);
    let retained = slot.state.lock().waiters.capacity();
    assert!(retained >= 4096);
    drop(owner);
    assert_eq!(slot.state.lock().waiters.capacity(), retained);
    let retry = activate(&slot);
    let value: Erased = Arc::new(Arc::new(23_u32));
    retry.publish(Ok(value)).unwrap();
    assert_eq!(slot.state.lock().waiters.capacity(), 0);
}
