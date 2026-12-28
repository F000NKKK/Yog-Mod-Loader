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

#[test]
fn scalar_observation_shares_completion_and_unregisters_without_owning_a_handle() {
    let source = TaskCompletionSource::new();
    let task = source.task();
    let abandoned = Arc::new(WakeCount::default());
    let live = Arc::new(WakeCount::default());
    let owning = Arc::new(WakeCount::default());
    let mut first = Box::pin(task.observe_value());
    let mut second = pin!(task.observe_value());
    let mut shared = pin!(task.observe());
    assert!(poll(first.as_mut(), &abandoned).is_pending());
    assert!(poll(second.as_mut(), &live).is_pending());
    assert!(poll(shared.as_mut(), &owning).is_pending());
    drop(first);
    assert!(source.try_set_result(f32::from_bits(0x7fc0_1234)));
    assert_eq!(abandoned.0.load(Ordering::SeqCst), 0);
    assert_eq!(live.0.load(Ordering::SeqCst), 1);
    assert_eq!(owning.0.load(Ordering::SeqCst), 1);
    for _ in 0..3 {
        let Poll::Ready(Ok(value)) = poll(second.as_mut(), &live) else {
            panic!("scalar")
        };
        assert_eq!(value.to_bits(), 0x7fc0_1234);
    }
    let Poll::Ready(Ok(value)) = poll(shared.as_mut(), &owning) else {
        panic!("shared")
    };
    assert!(Arc::ptr_eq(&value, &task.result().unwrap().unwrap()));
    assert_eq!(value.to_bits(), 0x7fc0_1234);
    let ready = Task::from_result(-0.0f32);
    let retained = ready.result().unwrap().unwrap();
    assert_eq!(Arc::strong_count(&retained), 2);
    let mut observer = pin!(ready.observe_value());
    assert_eq!(Arc::strong_count(&retained), 2);
    let Poll::Ready(Ok(value)) = poll(observer.as_mut(), &live) else {
        panic!("ready")
    };
    assert_eq!(value.to_bits(), (-0.0f32).to_bits());
    assert_eq!(Arc::strong_count(&retained), 2);

    let source = TaskCompletionSource::<i64>::new();
    let task = source.task();
    let mut observer = pin!(task.observe_value());
    assert!(poll(observer.as_mut(), &live).is_pending());
    assert!(source.try_set_error(TaskError::fault("original")));
    assert_eq!(
        poll(observer.as_mut(), &live),
        Poll::Ready(Err(TaskError::fault("original")))
    );
    let cancelled = Task::<i64>::from_error(TaskError::Cancelled);
    let mut observer = pin!(cancelled.observe_value());
    assert_eq!(
        poll(observer.as_mut(), &live),
        Poll::Ready(Err(TaskError::Cancelled))
    );
}

#[test]
#[ignore = "local release-mode scalar observation comparison"]
fn scalar_observation_benchmark() {
    use std::{hint::black_box, time::Instant};
    const CALLS: usize = 1 << 20;
    let ready = Task::from_result(42i64);
    let source = TaskCompletionSource::new();
    let pending = source.task();
    assert!(source.try_set_result(42i64));
    let mut cx = Context::from_waker(Waker::noop());
    for (name, task) in [("ready", &ready), ("settled", &pending)] {
        let mut owning = vec![];
        let mut scalar = vec![];
        for _ in 0..7 {
            let start = Instant::now();
            for _ in 0..CALLS {
                let mut observer = pin!(black_box(task).observe());
                let Poll::Ready(Ok(value)) = observer.as_mut().poll(&mut cx) else {
                    panic!("ready")
                };
                black_box(*value);
            }
            owning.push(start.elapsed().as_secs_f64() * 1e9 / CALLS as f64);
            let start = Instant::now();
            for _ in 0..CALLS {
                let mut observer = pin!(black_box(task).observe_value());
                let Poll::Ready(Ok(value)) = observer.as_mut().poll(&mut cx) else {
                    panic!("ready")
                };
                black_box(value);
            }
            scalar.push(start.elapsed().as_secs_f64() * 1e9 / CALLS as f64);
        }
        owning.sort_by(f64::total_cmp);
        scalar.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: owning {:.3} ns, scalar {:.3} ns; {owning:?} {scalar:?}",
            owning[3], scalar[3]
        );
    }
}

#[test]
fn completion_only_observers_preserve_noncopy_payload_identity_and_terminal_state() {
    struct Payload(Arc<AtomicUsize>);
    impl Drop for Payload {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let live = Arc::new(WakeCount::default());
    let abandoned = Arc::new(WakeCount::default());
    let owning = Arc::new(WakeCount::default());
    let source = TaskCompletionSource::new();
    let task = source.task();
    let mut first = Box::pin(task.observe_completion());
    let mut second = Box::pin(task.observe_completion());
    let mut shared = Box::pin(task.observe());
    assert!(poll(first.as_mut(), &abandoned).is_pending());
    assert!(poll(second.as_mut(), &live).is_pending());
    assert!(poll(shared.as_mut(), &owning).is_pending());
    drop(first);
    assert!(source.try_set_result(Payload(drops.clone())));
    assert_eq!(abandoned.0.load(Ordering::SeqCst), 0);
    assert_eq!(live.0.load(Ordering::SeqCst), 1);
    assert_eq!(owning.0.load(Ordering::SeqCst), 1);
    let retained = task.result().unwrap().unwrap();
    assert_eq!(Arc::strong_count(&retained), 2);
    for _ in 0..3 {
        assert_eq!(poll(second.as_mut(), &live), Poll::Ready(Ok(())));
        assert_eq!(Arc::strong_count(&retained), 2);
    }
    let Poll::Ready(Ok(value)) = poll(shared.as_mut(), &owning) else {
        panic!("owning")
    };
    assert!(Arc::ptr_eq(&value, &retained));
    drop(second);
    drop((shared, retained, value, task, source));
    assert_eq!(drops.load(Ordering::SeqCst), 1);

    let task = Task::from_result(Payload(drops.clone()));
    let retained = task.result().unwrap().unwrap();
    let mut ready = Box::pin(task.observe_completion());
    assert_eq!(Arc::strong_count(&retained), 2);
    assert_eq!(poll(ready.as_mut(), &live), Poll::Ready(Ok(())));
    assert_eq!(Arc::strong_count(&retained), 2);
    drop(ready);
    drop((retained, task));
    assert_eq!(drops.load(Ordering::SeqCst), 2);
    let source = TaskCompletionSource::<Payload>::new();
    let task = source.task();
    let mut pending = pin!(task.observe_completion());
    assert!(poll(pending.as_mut(), &live).is_pending());
    assert!(source.try_set_error(TaskError::fault("original")));
    assert_eq!(
        poll(pending.as_mut(), &live),
        Poll::Ready(Err(TaskError::fault("original")))
    );
    let cancelled = Task::<Payload>::from_error(TaskError::Cancelled);
    let mut observer = pin!(cancelled.observe_completion());
    assert_eq!(
        poll(observer.as_mut(), &live),
        Poll::Ready(Err(TaskError::Cancelled))
    );
}

#[test]
#[ignore = "local release-mode completion-only observation comparison"]
fn completion_observation_benchmark() {
    use std::{hint::black_box, time::Instant};
    const CALLS: usize = 1 << 20;
    let ready = Task::from_result(vec![1i64, 2, 3]);
    let source = TaskCompletionSource::new();
    let pending = source.task();
    assert!(source.try_set_result(vec![1i64, 2, 3]));
    let mut cx = Context::from_waker(Waker::noop());
    for (name, task) in [("ready", &ready), ("settled", &pending)] {
        let mut owning = vec![];
        let mut completion = vec![];
        for _ in 0..7 {
            let start = Instant::now();
            for _ in 0..CALLS {
                let mut observer = pin!(black_box(task).observe());
                // Both paths discard the result and retain its failure state.
                assert!(black_box(observer.as_mut().poll(&mut cx)).is_ready());
            }
            owning.push(start.elapsed().as_secs_f64() * 1e9 / CALLS as f64);
            let start = Instant::now();
            for _ in 0..CALLS {
                let mut observer = pin!(black_box(task).observe_completion());
                assert!(black_box(observer.as_mut().poll(&mut cx)).is_ready());
            }
            completion.push(start.elapsed().as_secs_f64() * 1e9 / CALLS as f64);
        }
        owning.sort_by(f64::total_cmp);
        completion.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: owning {:.3} ns, completion {:.3} ns; {owning:?} {completion:?}",
            owning[3], completion[3]
        );
    }
}

#[test]
fn guarded_wait_refuses_only_the_current_observer_and_unregisters_its_waker() {
    use std::sync::atomic::AtomicBool;
    let source = TaskCompletionSource::new();
    let plain = source.task();
    let blocked = Arc::new(AtomicBool::new(false));
    let task = plain.clone().with_wait_guard({
        let blocked = Arc::clone(&blocked);
        move || {
            blocked
                .load(Ordering::Acquire)
                .then(|| TaskError::fault("refused"))
        }
    });
    let dropped = Arc::new(WakeCount::default());
    let live = Arc::new(WakeCount::default());
    let mut owned = pin!(task.observe());
    let mut value = pin!(task.observe_value());
    let mut completion = pin!(task.observe_completion());
    let mut external = pin!(plain.observe());
    assert!(poll(owned.as_mut(), &dropped).is_pending());
    assert!(poll(value.as_mut(), &dropped).is_pending());
    assert!(poll(completion.as_mut(), &dropped).is_pending());
    assert!(poll(external.as_mut(), &live).is_pending());
    blocked.store(true, Ordering::Release);
    let error = TaskError::fault("refused");
    assert_eq!(
        poll(owned.as_mut(), &dropped),
        Poll::Ready(Err(error.clone()))
    );
    assert_eq!(
        poll(value.as_mut(), &dropped),
        Poll::Ready(Err(error.clone()))
    );
    assert_eq!(poll(completion.as_mut(), &dropped), Poll::Ready(Err(error)));
    assert_eq!(task.status(), TaskStatus::Pending);
    assert!(source.try_set_result(42));
    // All three refused observers remain alive here, but none is woken.
    assert_eq!(dropped.0.load(Ordering::SeqCst), 0);
    assert_eq!(live.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        poll(external.as_mut(), &live),
        Poll::Ready(Ok(Arc::new(42)))
    );
    // Terminal outcomes are never replaced with a contextual refusal.
    assert_eq!(
        poll(pin!(task.observe_value()).as_mut(), &live),
        Poll::Ready(Ok(42))
    );
    assert_eq!(*task.result().unwrap().unwrap(), 42);
}

#[test]
fn stacked_wait_guards_are_preserved_and_already_ready_tasks_remain_ready() {
    let source = TaskCompletionSource::<i32>::new();
    let wake = Arc::new(WakeCount::default());
    let first = source
        .task()
        .with_wait_guard(|| Some(TaskError::fault("first")));
    let both = first
        .clone()
        .with_wait_guard(|| Some(TaskError::fault("second")));
    assert_eq!(
        poll(pin!(both.observe()).as_mut(), &wake),
        Poll::Ready(Err(TaskError::fault("first")))
    );
    let second = source
        .task()
        .with_wait_guard(|| None)
        .with_wait_guard(|| Some(TaskError::fault("second")));
    assert_eq!(
        poll(pin!(second.observe_value()).as_mut(), &wake),
        Poll::Ready(Err(TaskError::fault("second")))
    );
    assert!(source.try_set_result(7));
    assert_eq!(
        poll(pin!(both.observe_value()).as_mut(), &wake),
        Poll::Ready(Ok(7))
    );
    let ready =
        Task::from_result(9).with_wait_guard(|| panic!("ready task must not invoke a wait guard"));
    assert_eq!(
        poll(pin!(ready.observe_value()).as_mut(), &wake),
        Poll::Ready(Ok(9))
    );
}

#[test]
fn guarded_input_is_not_a_completed_when_any_winner_and_single_joins_keep_guard() {
    let source = TaskCompletionSource::<i32>::new();
    let blocked = source
        .task()
        .with_wait_guard(|| Some(TaskError::fault("refused")));
    let other_source = TaskCompletionSource::new();
    let other = other_source.task();
    let wake = Arc::new(WakeCount::default());
    let any = Task::when_any(&[blocked.clone(), other.clone()]);
    assert!(!any.is_completed());
    assert!(other_source.try_set_result(9));
    assert_eq!(
        *any.result().unwrap().unwrap().result().unwrap().unwrap(),
        9
    );
    assert!(!blocked.is_completed());
    let all = Task::when_all_values(std::slice::from_ref(&blocked));
    let any_one = Task::when_any(std::slice::from_ref(&blocked));
    let error = TaskError::fault("refused");
    assert!(matches!(poll(pin!(all.observe()).as_mut(), &wake), Poll::Ready(Err(e)) if e==error));
    assert!(
        matches!(poll(pin!(any_one.observe()).as_mut(), &wake), Poll::Ready(Err(e)) if e==error)
    );
    assert!(!all.is_completed() && !any_one.is_completed());
    assert!(source.try_set_result(7));
    assert_eq!(all.result().unwrap().unwrap().as_slice(), [7]);
    assert_eq!(
        *any_one
            .result()
            .unwrap()
            .unwrap()
            .result()
            .unwrap()
            .unwrap(),
        7
    );
}

#[test]
fn guarded_combinations_with_one_actual_dependency_refuse_only_the_observer() {
    use std::sync::atomic::AtomicBool;

    let source = TaskCompletionSource::<i32>::new();
    let blocked = Arc::new(AtomicBool::new(true));
    let task = source.task().with_wait_guard({
        let blocked = Arc::clone(&blocked);
        move || {
            blocked
                .load(Ordering::Acquire)
                .then(|| TaskError::fault("refused"))
        }
    });
    let wake = Arc::new(WakeCount::default());
    let ready = Task::from_result(3);
    let all = Task::when_all_values(&[ready.clone(), task.clone(), ready, task.clone()]);
    let shared = Task::when_all(&[task.clone(), Task::from_result(4)]);
    let any = Task::when_any(&[task.clone(), task.clone()]);
    let error = TaskError::fault("refused");
    assert!(matches!(poll(pin!(all.observe()).as_mut(), &wake), Poll::Ready(Err(e)) if e==error));
    assert!(
        matches!(poll(pin!(shared.observe()).as_mut(), &wake), Poll::Ready(Err(e)) if e==error)
    );
    assert!(matches!(poll(pin!(any.observe()).as_mut(), &wake), Poll::Ready(Err(e)) if e==error));
    assert!(!all.is_completed() && !shared.is_completed() && !any.is_completed());

    let other_source = TaskCompletionSource::new();
    let other = other_source.task();
    let independent_all = Task::when_all_values(&[task.clone(), other.clone()]);
    let independent_any = Task::when_any(&[task.clone(), other]);
    assert!(poll(pin!(independent_all.observe()).as_mut(), &wake).is_pending());
    assert!(poll(pin!(independent_any.observe()).as_mut(), &wake).is_pending());
    let independent_failure = TaskError::fault("independent failure");
    assert!(other_source.try_set_error(independent_failure.clone()));
    assert_eq!(independent_all.result().unwrap(), Err(independent_failure));
    assert!(independent_any.result().unwrap().unwrap().is_faulted());

    blocked.store(false, Ordering::Release);
    assert!(poll(pin!(all.observe()).as_mut(), &wake).is_pending());
    assert!(source.try_set_result(7));
    assert_eq!(all.result().unwrap().unwrap().as_slice(), [3, 7, 3, 7]);
    assert_eq!(
        shared
            .result()
            .unwrap()
            .unwrap()
            .iter()
            .map(|v| **v)
            .collect::<Vec<_>>(),
        [7, 4]
    );
    assert_eq!(
        *any.result().unwrap().unwrap().result().unwrap().unwrap(),
        7
    );

    let unit_source = TaskCompletionSource::<()>::new();
    let unit = unit_source
        .task()
        .with_wait_guard(|| Some(TaskError::fault("unit refused")));
    let joined = Task::when_all_void(&[Task::from_result(()), unit.clone(), unit]);
    assert!(
        matches!(poll(pin!(joined.observe_completion()).as_mut(), &wake), Poll::Ready(Err(e)) if e==TaskError::fault("unit refused"))
    );
    assert!(unit_source.try_set_result(()));
    assert!(joined.is_completed_successfully());
}

#[test]
fn same_completion_retains_distinct_guards_without_repeating_aliases() {
    let source = TaskCompletionSource::<i32>::new();
    let first_calls = Arc::new(AtomicUsize::new(0));
    let second_calls = Arc::new(AtomicUsize::new(0));
    let first = source.task().with_wait_guard({
        let calls = Arc::clone(&first_calls);
        move || {
            calls.fetch_add(1, Ordering::SeqCst);
            None
        }
    });
    let second = source.task().with_wait_guard({
        let calls = Arc::clone(&second_calls);
        move || {
            calls.fetch_add(1, Ordering::SeqCst);
            Some(TaskError::fault("second guard"))
        }
    });
    let joined = Task::when_any(&[first.clone(), first, second.clone(), second]);
    let wake = Arc::new(WakeCount::default());
    assert!(
        matches!(poll(pin!(joined.observe()).as_mut(), &wake), Poll::Ready(Err(e)) if e==TaskError::fault("second guard"))
    );
    assert_eq!(first_calls.load(Ordering::SeqCst), 1);
    assert_eq!(second_calls.load(Ordering::SeqCst), 1);
    assert!(!joined.is_completed());
    assert!(source.try_set_result(11));
    assert_eq!(
        *joined.result().unwrap().unwrap().result().unwrap().unwrap(),
        11
    );
}
