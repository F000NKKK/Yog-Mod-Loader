use std::{
    future::{Future, IntoFuture},
    pin::{Pin, pin},
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, Wake, Waker},
    thread,
};

use yog_script_runtime::{CancellationSource, Task, TaskCompletionSource, TaskError, TaskStatus};
use yog_sync::Arc;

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

#[test]
fn ready_and_pending_outcomes_are_repeatably_shared_without_cloning_values() {
    struct Payload(usize);
    let source = TaskCompletionSource::new();
    let task = source.task();
    assert_eq!(task.status(), TaskStatus::Pending);
    assert!(task.result().is_none());
    let wake = Arc::new(WakeCount::default());
    let mut first = pin!(task.observe());
    let mut second = pin!(task.clone().into_future());
    assert!(poll(first.as_mut(), &wake).is_pending());
    assert!(poll(second.as_mut(), &wake).is_pending());
    assert!(source.try_set_result(Payload(42)));
    assert!(!source.try_set_error(TaskError::fault("too late")));
    assert_eq!(wake.0.load(Ordering::SeqCst), 2);
    let Poll::Ready(Ok(first)) = poll(first.as_mut(), &wake) else {
        panic!("first waiter")
    };
    let Poll::Ready(Ok(second)) = poll(second.as_mut(), &wake) else {
        panic!("second waiter")
    };
    assert!(Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(&first, &task.result().unwrap().unwrap()));
    assert_eq!(first.0, 42);
    assert!(task.is_completed_successfully());

    let ready = Task::from_result(Payload(7));
    let one = ready.result().unwrap().unwrap();
    let two = ready.result().unwrap().unwrap();
    assert!(Arc::ptr_eq(&one, &two));
    assert_eq!(one.0, 7);
}

#[test]
fn dropped_observer_unregisters_without_cancelling_other_waiters() {
    let source = TaskCompletionSource::new();
    let task = source.task();
    let abandoned = Arc::new(WakeCount::default());
    let live = Arc::new(WakeCount::default());
    let mut first = Box::pin(task.observe());
    let mut second = pin!(task.observe());
    assert!(poll(first.as_mut(), &abandoned).is_pending());
    assert!(poll(second.as_mut(), &live).is_pending());
    drop(first);
    assert!(!task.is_completed());
    assert!(source.try_set_result(9));
    assert_eq!(abandoned.0.load(Ordering::SeqCst), 0);
    assert_eq!(live.0.load(Ordering::SeqCst), 1);
    assert_eq!(poll(second.as_mut(), &live), Poll::Ready(Ok(Arc::new(9))));
}

#[test]
fn completion_source_races_settle_exactly_once_and_abandonment_wakes() {
    let source = Arc::new(TaskCompletionSource::new());
    let task = source.task();
    let wins = Arc::new(AtomicUsize::new(0));
    thread::scope(|threads| {
        for value in 0..16 {
            let source = Arc::clone(&source);
            let wins = Arc::clone(&wins);
            threads.spawn(move || {
                if source.try_set_result(value) {
                    wins.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
    });
    assert_eq!(wins.load(Ordering::SeqCst), 1);
    assert!(*task.result().unwrap().unwrap() < 16);
    let lost = TaskCompletionSource::<i32>::new();
    let task = lost.task();
    let wake = Arc::new(WakeCount::default());
    let mut observer = pin!(task.observe());
    assert!(poll(observer.as_mut(), &wake).is_pending());
    drop(lost);
    assert_eq!(wake.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        poll(observer.as_mut(), &wake),
        Poll::Ready(Err(TaskError::Abandoned))
    );
    assert!(task.is_faulted());
}

#[test]
fn cancellation_context_broadcasts_and_dropped_source_cancels() {
    let source = CancellationSource::new();
    let a = source.token();
    let b = a.clone();
    let wake = Arc::new(WakeCount::default());
    let mut first = pin!(a.cancelled());
    let mut second = pin!(b.cancelled());
    assert!(poll(first.as_mut(), &wake).is_pending());
    assert!(poll(second.as_mut(), &wake).is_pending());
    drop(source);
    assert!(a.is_cancelled() && b.is_cancelled());
    assert_eq!(wake.0.load(Ordering::SeqCst), 2);
    assert!(poll(first.as_mut(), &wake).is_ready());
    assert!(poll(second.as_mut(), &wake).is_ready());
}

#[test]
fn replacing_a_waker_does_not_notify_the_obsolete_executor() {
    let source = TaskCompletionSource::new();
    let task = source.task();
    let old = Arc::new(WakeCount::default());
    let new = Arc::new(WakeCount::default());
    let mut observer = pin!(task.observe());
    assert!(poll(observer.as_mut(), &old).is_pending());
    assert!(poll(observer.as_mut(), &new).is_pending());
    assert!(source.try_set_result(5));
    assert_eq!(old.0.load(Ordering::SeqCst), 0);
    assert_eq!(new.0.load(Ordering::SeqCst), 1);
    assert_eq!(poll(observer.as_mut(), &new), Poll::Ready(Ok(Arc::new(5))));
}

#[test]
fn authored_completion_source_does_not_abandon_an_observed_task() {
    use yog_script_runtime::ScriptCompletionSource;
    let source = ScriptCompletionSource::<i32>::new();
    let task = source.task();
    let wake = Arc::new(WakeCount::default());
    let mut observer = pin!(task.observe());
    assert!(poll(observer.as_mut(), &wake).is_pending());
    drop(source);
    assert!(!task.is_completed());
    assert_eq!(wake.0.load(Ordering::SeqCst), 0);
    assert!(poll(observer.as_mut(), &wake).is_pending());
}

#[test]
fn authored_completion_source_race_keeps_one_winner_and_one_result() {
    use yog_script_runtime::ScriptCompletionSource;
    let source = Arc::new(ScriptCompletionSource::<i32>::new());
    let task = source.task();
    let wins = Arc::new(AtomicUsize::new(0));
    thread::scope(|threads| {
        for value in 0..16 {
            let source = Arc::clone(&source);
            let wins = Arc::clone(&wins);
            threads.spawn(move || {
                let won = if value % 2 == 0 {
                    source.try_set_result(value)
                } else {
                    source.try_cancel()
                };
                if won {
                    wins.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
    });
    assert_eq!(wins.load(Ordering::SeqCst), 1);
    let before = task.status();
    assert!(source.set_result(42).is_err());
    assert!(source.cancel().is_err());
    drop(source);
    assert_eq!(task.status(), before);
}

#[test]
fn authored_exception_wakes_observers_and_shares_terminal_message() {
    use yog_script_runtime::ScriptCompletionSource;
    let source = ScriptCompletionSource::<i32>::new();
    let task = source.task();
    let wake = Arc::new(WakeCount::default());
    let mut first = pin!(task.observe());
    let mut second = pin!(task.observe());
    assert!(poll(first.as_mut(), &wake).is_pending());
    assert!(poll(second.as_mut(), &wake).is_pending());
    assert!(source.try_set_exception("failed"));
    assert_eq!(wake.0.load(Ordering::SeqCst), 2);
    let Poll::Ready(Err(TaskError::Fault(first))) = poll(first.as_mut(), &wake) else {
        panic!("first fault");
    };
    let Poll::Ready(Err(TaskError::Fault(second))) = poll(second.as_mut(), &wake) else {
        panic!("second fault");
    };
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(&*first, "failed");
    assert!(task.is_faulted());
    assert!(!source.try_set_exception("late"));
    assert!(!source.try_set_result(1));
    assert!(!source.try_cancel());
    assert_eq!(
        source.set_exception("late").unwrap_err().to_string(),
        "the task is settled already"
    );
}

#[test]
fn authored_exception_races_result_and_cancel_without_overwriting_winner() {
    use yog_script_runtime::ScriptCompletionSource;
    for _ in 0..256 {
        let source = ScriptCompletionSource::<i32>::new();
        let task = source.task();
        let wins = thread::scope(|threads| {
            let fault = threads.spawn(|| source.try_set_exception("failed"));
            let result = threads.spawn(|| source.try_set_result(42));
            let cancel = threads.spawn(|| source.try_cancel());
            [
                fault.join().unwrap(),
                result.join().unwrap(),
                cancel.join().unwrap(),
            ]
        });
        assert_eq!(wins.iter().filter(|&&won| won).count(), 1);
        assert!(task.is_completed());
        assert_eq!(task.is_faulted(), wins[0]);
        assert_eq!(task.is_completed_successfully(), wins[1]);
        assert_eq!(task.is_cancelled(), wins[2]);
    }
}
