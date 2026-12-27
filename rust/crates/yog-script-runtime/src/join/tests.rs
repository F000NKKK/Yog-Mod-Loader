use std::{sync::Barrier, thread};

use crate::{ScriptCompletionSource, Task, TaskCompletionSource, TaskError, TaskStatus};
use yog_sync::Arc;

#[test]
fn all_preserves_input_order_and_shared_nonclone_payloads() {
    struct Payload(i32);
    let first = TaskCompletionSource::new();
    let second = TaskCompletionSource::new();
    let a = first.task();
    let b = second.task();
    let joined = Task::when_all(&[a.clone(), b.clone(), a.clone()]);
    assert_eq!(a.observer_count(), 2);
    assert_eq!(b.observer_count(), 1);
    assert!(second.try_set_result(Payload(2)));
    assert_eq!(joined.status(), TaskStatus::Pending);
    assert!(first.try_set_result(Payload(1)));
    let result = joined.result().unwrap().unwrap();
    assert_eq!(
        result.iter().map(|item| item.0).collect::<Vec<_>>(),
        [1, 2, 1]
    );
    assert!(Arc::ptr_eq(&result[0], &result[2]));
    assert!(Arc::ptr_eq(&result[0], &a.result().unwrap().unwrap()));
    assert!(Arc::ptr_eq(&result, &joined.result().unwrap().unwrap()));
}

#[test]
fn all_fails_fast_and_detaches_without_cancelling_other_tasks() {
    for error in [
        TaskError::fault("first"),
        TaskError::Cancelled,
        TaskError::Abandoned,
    ] {
        let first = TaskCompletionSource::<i32>::new();
        let other = TaskCompletionSource::<i32>::new();
        let a = first.task();
        let b = other.task();
        let joined = Task::when_all(&[a, b.clone(), b.clone()]);
        assert_eq!(b.observer_count(), 2);
        assert!(first.try_set_error(error.clone()));
        assert_eq!(joined.result().unwrap().unwrap_err(), error);
        assert_eq!(b.observer_count(), 0);
        assert_eq!(b.status(), TaskStatus::Pending);
        assert!(other.try_set_result(9));
        assert_eq!(joined.result().unwrap().unwrap_err(), error);
    }
}

#[test]
fn any_returns_original_terminal_task_including_failures() {
    for error in [TaskError::fault("winner"), TaskError::Cancelled] {
        let first = TaskCompletionSource::<i32>::new();
        let second = TaskCompletionSource::<i32>::new();
        let a = first.task();
        let b = second.task();
        let joined = Task::when_any(&[a.clone(), b.clone(), b.clone()]);
        assert!(second.try_set_error(error.clone()));
        assert!(joined.is_completed_successfully());
        let winner = joined.result().unwrap().unwrap();
        assert_eq!(winner.pending_identity(), b.pending_identity());
        assert_eq!(winner.result().unwrap().unwrap_err(), error);
        assert_eq!(a.observer_count(), 0);
        assert!(first.try_set_result(5));
        assert_eq!(
            joined.result().unwrap().unwrap().pending_identity(),
            b.pending_identity()
        );
    }
}

#[test]
fn ready_and_empty_contracts_match_jvm() {
    let empty = Task::<i32>::when_all(&[]);
    assert!(empty.result().unwrap().unwrap().is_empty());
    assert!(Task::when_all_void(&[]).is_completed_successfully());
    assert!(!Task::<i32>::when_any(&[]).is_completed());
    let ready = Task::when_any(&[Task::from_result(3), Task::from_error(TaskError::Cancelled)]);
    assert_eq!(
        *ready.result().unwrap().unwrap().result().unwrap().unwrap(),
        3
    );
    let joined = Task::when_all(&[
        Task::<i32>::from_error(TaskError::Cancelled),
        Task::from_error(TaskError::fault("later")),
    ]);
    assert_eq!(joined.result().unwrap().unwrap_err(), TaskError::Cancelled);
    let void = ScriptCompletionSource::<()>::new();
    let joined = Task::when_all_void(&[void.task(), void.task()]);
    void.set_result(()).unwrap();
    assert!(joined.is_completed_successfully());
}

#[test]
fn combined_handle_or_observer_keeps_subscriptions_alive_only_as_needed() {
    let first = ScriptCompletionSource::<i32>::new();
    let task = first.task();
    let joined = Task::when_any(std::slice::from_ref(&task));
    let observer = joined.observe();
    drop(joined);
    assert_eq!(task.observer_count(), 1);
    drop(observer);
    assert_eq!(task.observer_count(), 0);
    let joined = Task::when_all(std::slice::from_ref(&task));
    drop(first);
    assert!(!joined.is_completed());
    assert_eq!(task.observer_count(), 1);
    drop(joined);
    assert_eq!(task.observer_count(), 0);
}

#[test]
fn registration_and_completion_races_have_one_winner_and_no_stranded_observer() {
    for iteration in 0..256 {
        let sources = [TaskCompletionSource::new(), TaskCompletionSource::new()];
        let tasks = [sources[0].task(), sources[1].task()];
        let barrier = Barrier::new(3);
        let (any, all) = thread::scope(|threads| {
            threads.spawn(|| {
                barrier.wait();
                sources[0].try_set_result(iteration);
            });
            threads.spawn(|| {
                barrier.wait();
                sources[1].try_set_result(-iteration);
            });
            barrier.wait();
            let any = Task::when_any(&tasks);
            let all = Task::when_all(&tasks);
            (any, all)
        });
        let winner = any.result().unwrap().unwrap();
        assert!(
            tasks
                .iter()
                .any(|task| task.pending_identity() == winner.pending_identity())
        );
        let values = all.result().unwrap().unwrap();
        assert_eq!((*values[0], *values[1]), (iteration, -iteration));
        assert!(tasks.iter().all(|task| task.observer_count() == 0));
    }
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn ready_void_join_bypasses_pending_coordinator() {
    use std::{hint::black_box, time::Instant};

    use super::{coordinator::Coordinator, unit::AllUnit};
    let tasks = [
        Task::from_result(()),
        Task::from_result(()),
        Task::from_result(()),
    ];
    const CALLS: usize = 1 << 17;
    let sample = |reference: bool| {
        let time = Instant::now();
        for _ in 0..CALLS {
            let tasks = black_box(&tasks);
            let result = if reference {
                Coordinator::subscribe(tasks, AllUnit::new(tasks.len()), 0)
            } else {
                Task::when_all_void(tasks)
            };
            assert!(black_box(result.is_completed_successfully()));
        }
        time.elapsed().as_secs_f64() * 1e9 / CALLS as f64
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
        "ready void combination (3 inputs), ns/op: forced subscription p50 {:.3}; terminal-prefix p50 {:.3}; samples {before:?} {after:?}",
        before[9], after[9],
    );
}

#[test]
fn scalar_combination_has_a_dense_repeatable_result_without_retaining_element_arcs() {
    let one = TaskCompletionSource::new();
    let two = TaskCompletionSource::new();
    let first = one.task();
    let other = two.task();
    let combined = Task::when_all_values(&[first.clone(), other.clone(), first.clone()]);
    assert!(two.try_set_result(f32::from_bits(0xffc12345)));
    assert!(combined.result().is_none());
    assert!(one.try_set_result(f32::from_bits(0x80000000)));
    let result = combined.result().unwrap().unwrap();
    assert_eq!(
        result
            .iter()
            .map(|value| value.to_bits())
            .collect::<Vec<_>>(),
        [0x80000000, 0xffc12345, 0x80000000]
    );
    assert!(Arc::ptr_eq(&result, &combined.result().unwrap().unwrap()));
    assert_eq!(Arc::strong_count(&first.result().unwrap().unwrap()), 2);
    assert_eq!(Arc::strong_count(&other.result().unwrap().unwrap()), 2);
    assert_eq!(
        std::mem::size_of_val(result.as_slice()),
        3 * std::mem::size_of::<f32>()
    );
    assert!(
        Task::<i32>::when_all_values(&[])
            .result()
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn dense_copy_join_needs_no_default_payload_and_keeps_completion_order() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Record {
        key: std::num::NonZeroU32,
        sample: i64,
    }
    let a = Record {
        key: 1.try_into().unwrap(),
        sample: i64::MIN,
    };
    let b = Record {
        key: 2.try_into().unwrap(),
        sample: i64::MAX,
    };
    let first = TaskCompletionSource::new();
    let second = TaskCompletionSource::new();
    let joined = Task::when_all_values(&[first.task(), second.task(), first.task()]);
    assert!(second.try_set_result(b));
    assert_eq!(joined.status(), TaskStatus::Pending);
    assert!(first.try_set_result(a));
    let result = joined.result().unwrap().unwrap();
    assert_eq!(result.as_slice(), [a, b, a]);
    assert!(Arc::ptr_eq(&result, &joined.result().unwrap().unwrap()));
    assert_eq!(
        std::mem::size_of_val(result.as_slice()),
        3 * std::mem::size_of::<Record>()
    );
    assert!(
        Task::<Record>::when_all_values(&[])
            .result()
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        Task::when_all_values(&[Task::from_result(b), Task::from_result(a)])
            .result()
            .unwrap()
            .unwrap()
            .as_slice(),
        [b, a]
    );
}

#[test]
fn dense_copy_join_does_not_call_user_clone() {
    #[derive(Debug, Copy, PartialEq, Eq)]
    struct Record(i32);
    #[allow(clippy::non_canonical_clone_impl)]
    impl Clone for Record {
        fn clone(&self) -> Self {
            panic!("copy join must not invoke Clone")
        }
    }
    let first = TaskCompletionSource::new();
    let joined = Task::when_all_values(&[first.task(), Task::from_result(Record(2)), first.task()]);
    assert!(first.try_set_result(Record(1)));
    assert_eq!(
        joined.result().unwrap().unwrap().as_slice(),
        [Record(1), Record(2), Record(1)]
    );
}

#[test]
fn dense_copy_join_handles_concurrent_out_of_order_results() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Record(std::num::NonZeroU32, i32);
    let sources = (0..32)
        .map(|_| TaskCompletionSource::new())
        .collect::<Vec<_>>();
    let tasks = sources
        .iter()
        .rev()
        .map(TaskCompletionSource::task)
        .chain(sources.iter().map(TaskCompletionSource::task))
        .collect::<Vec<_>>();
    let joined = Task::when_all_values(&tasks);
    let start = Barrier::new(8);
    thread::scope(|scope| {
        let start = &start;
        for (worker, batch) in sources.chunks(4).enumerate() {
            scope.spawn(move || {
                start.wait();
                for (offset, source) in batch.iter().enumerate() {
                    let id = (worker * 4 + offset + 1) as u32;
                    assert!(source.try_set_result(Record(id.try_into().unwrap(), -(id as i32))));
                }
            });
        }
    });
    let result = joined.result().unwrap().unwrap();
    assert_eq!(result.len(), 64);
    for (record, expected) in result.iter().zip((1..=32).rev().chain(1..=32)) {
        assert_eq!(record.0.get(), expected);
        assert_eq!(record.1, -(expected as i32));
    }
}

#[test]
fn dense_copy_join_retires_partial_results_on_failure_and_cancel() {
    let input = std::num::NonZeroU32::new(7).unwrap();
    for cancel in [false, true] {
        let first = TaskCompletionSource::new();
        let other = TaskCompletionSource::new();
        let pending = other.task();
        let joined =
            Task::when_all_values(&[Task::from_result(input), first.task(), pending.clone()]);
        let error = if cancel {
            TaskError::Cancelled
        } else {
            TaskError::fault("first failure")
        };
        assert!(first.try_set_error(error.clone()));
        assert_eq!(joined.result().unwrap().unwrap_err(), error);
        assert_eq!(pending.observer_count(), 0);
        assert!(other.try_set_result(input));
    }
}

#[test]
fn scalar_combination_drops_loser_observers_on_first_fault() {
    let first = TaskCompletionSource::<i32>::new();
    let second = TaskCompletionSource::<i32>::new();
    let pending = second.task();
    let joined = Task::when_all_values(&[first.task(), pending.clone()]);
    assert_eq!(pending.observer_count(), 1);
    assert!(first.try_set_error(TaskError::fault("first")));
    assert_eq!(
        joined.result().unwrap().unwrap_err(),
        TaskError::fault("first")
    );
    assert_eq!(pending.observer_count(), 0);
    assert!(second.try_set_result(9));
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn scalar_join_avoids_retaining_reference_counted_elements() {
    use std::{hint::black_box, time::Instant};

    let tasks = (0..128).map(Task::from_result).collect::<Vec<_>>();
    const CALLS: usize = 1 << 14;
    let sample = |shared: bool| {
        let start = Instant::now();
        for _ in 0..CALLS {
            let tasks = black_box(&tasks);
            let sum: i32 = if shared {
                let joined = Task::when_all(tasks).result().unwrap().unwrap();
                joined.iter().map(|value| **value).sum()
            } else {
                let joined = Task::when_all_values(tasks).result().unwrap().unwrap();
                joined.iter().copied().sum()
            };
            assert_eq!(black_box(sum), 8128);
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
        "128 ready scalar values and sum: shared p50 {:.3} ns; dense p50 {:.3} ns; samples {before:?} {after:?}",
        before[9], after[9],
    );
}

#[test]
fn all_publishes_selected_fault_even_if_a_retired_result_panics_on_drop() {
    struct Payload;
    impl Drop for Payload {
        fn drop(&mut self) {
            panic!("retired result");
        }
    }

    let first = TaskCompletionSource::new();
    let second = TaskCompletionSource::<Payload>::new();
    let other = TaskCompletionSource::<Payload>::new();
    let pending = other.task();
    let combined = Task::when_all(&[first.task(), second.task(), pending.clone()]);
    let wakes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    struct CountWake(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl std::task::Wake for CountWake {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let waker = std::task::Waker::from(std::sync::Arc::new(CountWake(wakes.clone())));
    let mut observer = combined.observe();
    assert!(
        std::future::Future::poll(
            std::pin::Pin::new(&mut observer),
            &mut std::task::Context::from_waker(&waker),
        )
        .is_pending()
    );
    assert!(first.try_set_result(Payload));
    drop(first);
    let error = TaskError::fault("second task");
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        second.try_set_error(error.clone());
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"retired result"));
    assert_eq!(pending.observer_count(), 0);
    assert_eq!(pending.status(), TaskStatus::Pending);
    assert_eq!(combined.status(), TaskStatus::Faulted);
    assert_eq!(wakes.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_eq!(combined.result().unwrap().err(), Some(error));
}

#[test]
fn all_retires_multiple_panicking_results_and_preserves_first_panic() {
    struct Payload(&'static str, Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for Payload {
        fn drop(&mut self) {
            self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            std::panic::panic_any(self.0);
        }
    }

    let drops = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let first = TaskCompletionSource::new();
    let second = TaskCompletionSource::new();
    let third = TaskCompletionSource::<Payload>::new();
    let combined = Task::when_all(&[first.task(), second.task(), third.task()]);
    assert!(first.try_set_result(Payload("first retired", drops.clone())));
    assert!(second.try_set_result(Payload("second retired", drops.clone())));
    drop(first);
    drop(second);
    let error = TaskError::fault("third task");
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        third.try_set_error(error.clone());
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"first retired"));
    assert_eq!(drops.load(std::sync::atomic::Ordering::Relaxed), 2);
    assert_eq!(combined.result().unwrap().err(), Some(error));
}
