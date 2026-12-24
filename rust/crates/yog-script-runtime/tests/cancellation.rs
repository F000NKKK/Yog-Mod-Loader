use std::{
    future::{Future, pending},
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, Wake, Waker},
};

use yog_script_runtime::{CancellationToken, CancellationTokenSource, TaskError};
use yog_sync::Arc;

#[derive(Default)]
struct WakeCount(AtomicUsize);
impl Wake for WakeCount {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn default_token_never_cancels_or_registers_a_waker() {
    let token = CancellationToken::default();
    assert!(!token.can_be_cancelled());
    assert!(!token.is_cancelled());
    assert_eq!(token.throw_if_cancellation_requested(), Ok(()));
    let wake = Arc::new(WakeCount::default());
    let waker = Waker::from(Arc::clone(&wake));
    let mut cx = Context::from_waker(&waker);
    let mut observer = pin!(token.cancelled());
    assert!(observer.as_mut().poll(&mut cx).is_pending());
    let mut operation = pin!(token.race(async { Ok(42) }));
    assert_eq!(operation.as_mut().poll(&mut cx), Poll::Ready(Ok(42)));
    assert_eq!(wake.0.load(Ordering::SeqCst), 0);
}

#[test]
fn deep_linked_contexts_share_parent_signal_and_deduplicate_ancestry() {
    let root = CancellationTokenSource::new();
    let other = CancellationTokenSource::new();
    let mut descendants = vec![CancellationTokenSource::linked(&[root.token()])];
    for _ in 0..96 {
        let parent = descendants.last().unwrap().token();
        descendants.push(CancellationTokenSource::linked(&[
            parent.clone(),
            parent,
            other.token(),
            root.token(),
            CancellationToken::none(),
        ]));
    }
    let leaf = descendants.last().unwrap().token();
    let wake = Arc::new(WakeCount::default());
    let waker = Waker::from(Arc::clone(&wake));
    let mut cx = Context::from_waker(&waker);
    let mut observer = pin!(leaf.cancelled());
    assert!(observer.as_mut().poll(&mut cx).is_pending());
    root.cancel();
    assert_eq!(wake.0.load(Ordering::SeqCst), 1);
    assert!(observer.as_mut().poll(&mut cx).is_ready());
    assert!(
        descendants
            .iter()
            .all(CancellationTokenSource::is_cancelled)
    );
    assert!(!other.is_cancelled());
    assert_eq!(
        leaf.throw_if_cancellation_requested(),
        Err(TaskError::Cancelled)
    );
}

#[test]
fn child_cancel_does_not_cancel_parents_and_late_links_observe_terminal_state() {
    let parent = CancellationTokenSource::new();
    let child = CancellationTokenSource::linked(&[parent.token()]);
    child.cancel();
    assert!(!parent.is_cancelled());
    let late = CancellationTokenSource::linked(&[child.token(), parent.token()]);
    assert!(late.is_cancelled());
}

#[test]
fn dropping_wait_removes_all_parent_registrations() {
    let first = CancellationTokenSource::new();
    let second = CancellationTokenSource::new();
    let child = CancellationTokenSource::linked(&[first.token(), second.token()]);
    let token = child.token();
    let abandoned = Arc::new(WakeCount::default());
    let live = Arc::new(WakeCount::default());
    let mut removed = Box::pin(token.cancelled());
    let mut kept = pin!(token.cancelled());
    let waker = Waker::from(Arc::clone(&abandoned));
    assert!(
        removed
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    let waker = Waker::from(Arc::clone(&live));
    let mut cx = Context::from_waker(&waker);
    assert!(kept.as_mut().poll(&mut cx).is_pending());
    drop(removed);
    second.cancel();
    assert_eq!(abandoned.0.load(Ordering::SeqCst), 0);
    assert_eq!(live.0.load(Ordering::SeqCst), 1);
    assert!(kept.as_mut().poll(&mut cx).is_ready());
    assert!(!first.is_cancelled());
}

#[test]
fn cancellation_selection_is_eager_and_cancellation_wins_a_ready_tie() {
    let source = CancellationTokenSource::new();
    let token = source.token();
    let wake = Arc::new(WakeCount::default());
    let waker = Waker::from(Arc::clone(&wake));
    let mut cx = Context::from_waker(&waker);
    let mut operation = pin!(token.race(pending::<Result<i32, TaskError>>()));
    assert!(operation.as_mut().poll(&mut cx).is_pending());
    source.cancel();
    assert_eq!(wake.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        operation.as_mut().poll(&mut cx),
        Poll::Ready(Err(TaskError::Cancelled))
    );
    let mut ready = pin!(token.race(async { panic!("must not poll after cancellation") }));
    let value: Poll<Result<i32, TaskError>> = ready.as_mut().poll(&mut cx);
    assert_eq!(value, Poll::Ready(Err(TaskError::Cancelled)));
}
