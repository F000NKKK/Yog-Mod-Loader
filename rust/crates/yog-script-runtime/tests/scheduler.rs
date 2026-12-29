use std::{
    collections::HashSet,
    future::{Future, pending},
    num::NonZeroUsize,
    pin::{Pin, pin},
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use yog_script_runtime::{
    CancellationSource, DriverPlan, Scheduler, SchedulerPlan, Task, TaskCompletionSource,
    TaskError, TaskFuture, TaskStatus,
};
use yog_sync::{Arc, Mutex};

struct ThreadWake(thread::Thread);
impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(value) => return value,
            Poll::Pending => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(
                    !remaining.is_zero(),
                    "scheduler failed to wake the observer"
                );
                thread::park_timeout(remaining);
            }
        }
    }
}

fn scheduler(workers: usize) -> Scheduler {
    Scheduler::new(NonZeroUsize::new(workers).unwrap()).unwrap()
}

#[test]
fn many_eager_suspended_tasks_share_only_the_configured_worker_pool() {
    let scheduler = scheduler(2);
    let gate = TaskCompletionSource::new();
    let worker_ids = Arc::new(Mutex::new(HashSet::new()));
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let tasks: Vec<_> = (0..256)
        .map(|value| {
            let gate = gate.task();
            let worker_ids = Arc::clone(&worker_ids);
            let started_tx = started_tx.clone();
            scheduler
                .spawn(async move {
                    worker_ids.lock().insert(thread::current().id());
                    started_tx.send(()).unwrap();
                    gate.observe().await.unwrap();
                    worker_ids.lock().insert(thread::current().id());
                    value
                })
                .task()
        })
        .collect();
    // Every task starts before being awaited. All are suspended on one gate.
    for _ in 0..tasks.len() {
        started_rx.recv_timeout(Duration::from_secs(8)).unwrap();
    }
    assert!(tasks.iter().all(|task| !task.is_completed()));
    gate.try_set_result(());
    for (index, task) in tasks.iter().enumerate() {
        assert_eq!(*wait(task.observe()).unwrap(), index);
    }
    assert!(!worker_ids.lock().is_empty());
    assert!(worker_ids.lock().len() <= 2);
}

/// A stackless typed continuation like a compiler emits: a field holding
/// the first await's future, a discriminant, and a captured scalar.
struct Frame {
    step: Step,
    observed: TaskFuture<u64>,
    captured: u64,
    resumes: Arc<AtomicUsize>,
}

enum Step {
    Await,
    Finished,
}

impl Future for Frame {
    type Output = u64;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        match self.step {
            Step::Await => match Pin::new(&mut self.observed).poll(cx) {
                Poll::Pending => Poll::Pending,
                Poll::Ready(Ok(value)) => {
                    self.step = Step::Finished;
                    self.resumes.fetch_add(1, Ordering::SeqCst);
                    Poll::Ready(self.captured + *value)
                }
                Poll::Ready(Err(error)) => panic!("{error}"),
            },
            Step::Finished => panic!("a completed frame must not be resumed"),
        }
    }
}

#[test]
fn typed_frame_resumes_once_and_its_result_can_be_awaited_repeatedly() {
    let scheduler = scheduler(2);
    let gate = TaskCompletionSource::new();
    let resumes = Arc::new(AtomicUsize::new(0));
    let scheduled = scheduler.spawn(Frame {
        step: Step::Await,
        observed: gate.task().observe(),
        captured: 41,
        resumes: Arc::clone(&resumes),
    });
    let task = scheduled.task();
    assert!(!task.is_completed());
    gate.try_set_result(1);
    let first = wait(task.observe()).unwrap();
    let second = wait(task.observe()).unwrap();
    assert_eq!(*first, 42);
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(resumes.load(Ordering::SeqCst), 1);
}

#[test]
fn fault_cancellation_and_shutdown_settle_observers_and_keep_pool_alive() {
    let scheduler = scheduler(2);
    let failed = scheduler
        .spawn(async {
            if true {
                panic!("frame fault");
            }
            1
        })
        .task();
    assert_eq!(wait(failed.observe()), Err(TaskError::fault("frame fault")));
    assert_eq!(failed.status(), TaskStatus::Faulted);
    let returned_error = scheduler
        .spawn_fallible(async { Err::<i32, _>(TaskError::fault("explicit failure")) })
        .task();
    assert_eq!(
        wait(returned_error.observe()),
        Err(TaskError::fault("explicit failure"))
    );
    assert_eq!(
        *wait(scheduler.spawn(async { 7 }).task().observe()).unwrap(),
        7
    );

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let cancelled = scheduler.spawn(async move {
        started_tx.send(()).unwrap();
        pending::<i32>().await
    });
    started_rx.recv_timeout(Duration::from_secs(8)).unwrap();
    let task = cancelled.task();
    cancelled.cancel();
    assert_eq!(wait(task.observe()), Err(TaskError::Cancelled));
    assert!(task.is_cancelled());

    let pending = scheduler.spawn(pending::<i32>()).task();
    scheduler.shutdown(Duration::from_secs(2));
    assert_eq!(wait(pending.observe()), Err(TaskError::Cancelled));
}

#[test]
fn cooperative_context_cancels_before_first_poll_or_while_suspended() {
    let scheduler = scheduler(2);
    let context = CancellationSource::new();
    let observed = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let task = scheduler
        .spawn_with_cancellation(context.token(), async move {
            started_tx.send(()).unwrap();
            pending::<i32>().await
        })
        .task();
    started_rx.recv_timeout(Duration::from_secs(8)).unwrap();
    context.cancel();
    assert_eq!(wait(task.observe()), Err(TaskError::Cancelled));
    let never = scheduler
        .spawn_with_cancellation(context.token(), {
            let observed = Arc::clone(&observed);
            async move {
                observed.fetch_add(1, Ordering::SeqCst);
                1
            }
        })
        .task();
    assert_eq!(wait(never.observe()), Err(TaskError::Cancelled));
    assert_eq!(observed.load(Ordering::SeqCst), 0);
}

#[test]
fn timer_driver_resumes_without_busy_wait_and_terminal_result_wins_over_cancel() {
    let scheduler = scheduler(2);
    let scheduled = scheduler.spawn(async {
        tokio::time::sleep(Duration::from_millis(5)).await;
        37
    });
    let task = scheduled.task();
    assert_eq!(*wait(task.observe()).unwrap(), 37);
    scheduled.cancel();
    assert_eq!(*wait(task.observe()).unwrap(), 37);
    assert_eq!(task.status(), TaskStatus::Succeeded);
}

#[test]
fn constant_scheduler_plan_selects_only_required_drivers() {
    const WORKERS: NonZeroUsize = NonZeroUsize::new(2).unwrap();
    const COMPUTE: SchedulerPlan = SchedulerPlan::new(WORKERS, DriverPlan::Compute);
    const TIMER: SchedulerPlan = SchedulerPlan::new(WORKERS, DriverPlan::Timers);
    let compute = Scheduler::from_plan(COMPUTE).unwrap();
    assert_eq!(
        *wait(compute.spawn(async { 3 }).task().observe()).unwrap(),
        3
    );
    let missing = compute
        .spawn(async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            9
        })
        .task();
    assert!(matches!(wait(missing.observe()), Err(TaskError::Fault(_))));
    let timer = Scheduler::from_plan(TIMER).unwrap();
    let elapsed = timer
        .spawn(async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            7
        })
        .task();
    assert_eq!(*wait(elapsed.observe()).unwrap(), 7);
}

#[test]
fn eager_start_runs_prefix_on_caller_and_moves_only_suspended_frames() {
    let calls = Arc::new(AtomicUsize::new(0));
    let caller = thread::current().id();
    let gate = TaskCompletionSource::new();
    let scheduler = scheduler(2);
    let task = scheduler.with_context(|| {
        let calls = Arc::clone(&calls);
        let gate = gate.task();
        yog_script_runtime::Task::start(async move {
            assert_eq!(thread::current().id(), caller);
            calls.fetch_add(1, Ordering::SeqCst);
            gate.observe().await?;
            assert_ne!(thread::current().id(), caller);
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(17)
        })
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!task.is_completed());
    gate.try_set_result(());
    assert_eq!(*wait(task.observe()).unwrap(), 17);
    assert_eq!(*wait(task.observe()).unwrap(), 17);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    scheduler.shutdown(Duration::from_secs(1));
}

#[test]
fn eager_start_without_a_scheduler_only_allows_completed_frames() {
    let ready = yog_script_runtime::Task::start(async { Ok(3) });
    assert!(ready.is_completed_successfully());
    assert_eq!(*ready.result().unwrap().unwrap(), 3);
    let failed =
        yog_script_runtime::Task::<i32>::start(async { Err(TaskError::fault("initial failure")) });
    assert_eq!(
        failed.result().unwrap().unwrap_err(),
        TaskError::fault("initial failure")
    );
    let pending = yog_script_runtime::Task::<i32>::start(pending());
    assert!(pending.is_faulted());
    let panicked = yog_script_runtime::Task::<i32>::start(async { panic!("eager unwind") });
    assert_eq!(
        panicked.result().unwrap().unwrap_err(),
        TaskError::fault("eager unwind")
    );

    // A single-threaded executor is not the native M:N host contract.
    let single = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let _entered = single.enter();
    let rejected = yog_script_runtime::Task::<i32>::start(std::future::pending());
    assert!(rejected.is_faulted());
}

#[test]
fn linked_context_cancels_many_waiters_without_a_parent_worker() {
    let scheduler = scheduler(2);
    let parent = CancellationSource::new();
    let other = CancellationSource::new();
    let linked = CancellationSource::linked(&[parent.token(), other.token()]);
    let tasks: Vec<_> = (0..256)
        .map(|_| {
            scheduler
                .spawn_with_cancellation(linked.token(), pending::<i32>())
                .task()
        })
        .collect();
    assert!(tasks.iter().all(|task| !task.is_completed()));
    parent.cancel();
    for task in tasks {
        assert_eq!(wait(task.observe()), Err(TaskError::Cancelled));
    }
    assert!(!other.is_cancelled());
    assert_eq!(
        *wait(scheduler.spawn(async { 7 }).task().observe()).unwrap(),
        7
    );
}

#[test]
fn deadlines_use_the_existing_timer_driver_and_validation_does_not_disarm() {
    let compute = Scheduler::from_plan(SchedulerPlan::new(
        NonZeroUsize::new(2).unwrap(),
        DriverPlan::Compute,
    ))
    .unwrap();
    let timer = scheduler(2);
    let source = CancellationSource::new();
    assert!(source.cancel_after(&compute, Duration::ZERO).is_err());
    assert!(!source.is_cancelled());
    source
        .cancel_after(&timer, Duration::from_millis(250))
        .unwrap();
    assert!(source.cancel_after(&compute, Duration::ZERO).is_err());
    let token = source.token();
    assert_eq!(
        *wait(
            timer
                .spawn(async move {
                    token.cancelled().await;
                    42
                })
                .task()
                .observe()
        )
        .unwrap(),
        42
    );
    assert!(source.is_cancelled());
}

#[test]
fn deadlines_can_be_replaced_and_cleared_without_old_wakeups() {
    let scheduler = scheduler(2);
    let source = CancellationSource::new();
    source
        .cancel_after(&scheduler, Duration::from_millis(250))
        .unwrap();
    source
        .cancel_after(&scheduler, Duration::from_secs(60))
        .unwrap();
    // The superseded short timer must not cancel the longer deadline.
    thread::sleep(Duration::from_millis(350));
    assert!(!source.is_cancelled());
    source.clear_deadline();
    source
        .cancel_after(&scheduler, Duration::from_millis(250))
        .unwrap();
    source.clear_deadline();
    thread::sleep(Duration::from_millis(350));
    assert!(!source.is_cancelled());
    source.cancel_after(&scheduler, Duration::ZERO).unwrap();
    let token = source.token();
    wait(
        scheduler
            .spawn(async move { token.cancelled().await })
            .task()
            .observe(),
    )
    .unwrap();
    assert!(source.is_cancelled());
}

#[test]
fn many_deadlines_and_linked_cancellation_share_one_scheduler() {
    let scheduler = scheduler(2);
    let sources: Vec<_> = (0..256).map(|_| CancellationSource::new()).collect();
    let waits: Vec<_> = sources
        .iter()
        .map(|source| {
            let token = source.token();
            scheduler
                .spawn(async move { token.cancelled().await })
                .task()
        })
        .collect();
    for source in &sources {
        source
            .cancel_after(&scheduler, Duration::from_millis(1))
            .unwrap();
    }
    for task in waits {
        wait(task.observe()).unwrap();
    }
    assert!(sources.iter().all(CancellationSource::is_cancelled));

    let parent = CancellationSource::new();
    let child = CancellationSource::linked(&[parent.token()]);
    child
        .cancel_after(&scheduler, Duration::from_secs(60))
        .unwrap();
    let token = child.token();
    let observed = scheduler
        .spawn(async move { token.cancelled().await })
        .task();
    parent.cancel();
    wait(observed.observe()).unwrap();
    assert!(child.is_cancelled());
    child.clear_deadline();

    let dropped = CancellationSource::new();
    dropped
        .cancel_after(&scheduler, Duration::from_secs(60))
        .unwrap();
    let token = dropped.token();
    drop(dropped);
    assert!(token.is_cancelled());
    assert_eq!(
        *wait(scheduler.spawn(async { 7 }).task().observe()).unwrap(),
        7
    );
}

#[test]
fn manual_cancel_cannot_lose_to_concurrent_deadline_replacement() {
    let scheduler = scheduler(2);
    for _ in 0..128 {
        let source = CancellationSource::new();
        thread::scope(|threads| {
            threads.spawn(|| {
                source.cancel_after(&scheduler, Duration::ZERO).unwrap();
                source.clear_deadline();
                source
                    .cancel_after(&scheduler, Duration::from_secs(60))
                    .unwrap();
            });
            threads.spawn(|| source.cancel());
        });
        assert!(source.is_cancelled());
    }
}

#[test]
fn a_deadline_can_be_rearmed_after_its_original_scheduler_shuts_down() {
    let first = scheduler(2);
    let source = CancellationSource::new();
    source
        .cancel_after(&first, Duration::from_secs(60))
        .unwrap();
    first.shutdown(Duration::from_secs(1));
    assert!(!source.is_cancelled());
    let second = scheduler(2);
    source
        .cancel_after(&second, Duration::from_millis(250))
        .unwrap();
    // An unrepresentable duration must fail without replacing the live timer.
    assert!(source.cancel_after(&second, Duration::MAX).is_err());
    let token = source.token();
    wait(
        second
            .spawn(async move { token.cancelled().await })
            .task()
            .observe(),
    )
    .unwrap();
    assert!(source.is_cancelled());
}

#[test]
fn independent_owned_batch_runs_on_shared_workers_and_preserves_order() {
    // All four groups must start concurrently. They finish in an intentionally
    // different order, but the externally visible barrier retains source order.
    let scheduler = scheduler(4);
    let gate = Arc::new(std::sync::Barrier::new(4));
    let ids = Arc::new(Mutex::new(HashSet::new()));
    let results = wait(scheduler.map_owned((0..16).collect::<Vec<_>>(), {
        let gate = Arc::clone(&gate);
        let ids = Arc::clone(&ids);
        move |value| {
            ids.lock().insert(thread::current().id());
            if value % 4 == 0 {
                gate.wait();
            }
            if value < 4 {
                thread::sleep(Duration::from_millis(1));
            }
            Ok(value * value)
        }
    }))
    .unwrap();
    assert_eq!(results, (0..16).map(|v| v * v).collect::<Vec<_>>());
    assert_eq!(ids.lock().len(), 4);
}

#[test]
fn owned_batch_has_empty_sequential_and_fault_routes() {
    let scheduler = scheduler(2);
    let empty = wait(scheduler.map_owned(Vec::<u32>::new(), |_| Ok(1))).unwrap();
    assert!(empty.is_empty());
    assert_eq!(
        wait(scheduler.map_owned(vec![5], |v| Ok(v + 1))).unwrap(),
        [6]
    );
    let failure = wait(scheduler.map_owned(vec![1, 2, 3, 4], |v| {
        if v == 2 {
            Err(TaskError::fault("child failed"))
        } else {
            Ok(v)
        }
    }));
    assert_eq!(failure, Err(TaskError::fault("child failed")));
}

#[test]
fn cooperative_yield_suspends_without_timer_driver_and_is_repeatable_when_saved() {
    use yog_script_runtime::Task;
    let scheduler = Scheduler::from_plan(SchedulerPlan::new(
        NonZeroUsize::new(2).unwrap(),
        DriverPlan::Compute,
    ))
    .unwrap();
    // A fused immediate await suspends in the caller's frame.
    scheduler.with_context(|| {
        let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
        let mut future = pin!(Task::<()>::await_yield());
        let mut context = Context::from_waker(&waker);
        assert!(future.as_mut().poll(&mut context).is_pending());
        assert_eq!(future.as_mut().poll(&mut context), Poll::Ready(Ok(())));
    });
    let saved = scheduler.with_context(Task::<()>::start_yield);
    wait(saved.observe()).unwrap();
    wait(saved.observe()).unwrap();
    let outside = Task::<()>::start_yield();
    assert!(matches!(outside.result(), Some(Err(TaskError::Fault(_)))));
}

struct PanickingFaultPayload;

impl Drop for PanickingFaultPayload {
    fn drop(&mut self) {
        panic!("fault payload destructor");
    }
}

#[test]
fn eager_frame_preserves_fault_when_panic_payload_drop_panics() {
    let task = yog_script_runtime::Task::<i32>::start(async {
        std::panic::panic_any(PanickingFaultPayload);
    });
    assert_eq!(
        task.result(),
        Some(Err(TaskError::fault("non-string panic payload")))
    );
    assert!(task.is_faulted());
}

#[test]
fn suspended_worker_preserves_fault_when_panic_payload_drop_panics() {
    let scheduler = scheduler(2);
    let source = TaskCompletionSource::new();
    let gate = source.task();
    let task = scheduler.with_context(|| {
        yog_script_runtime::Task::<i32>::start(async move {
            gate.observe().await?;
            std::panic::panic_any(PanickingFaultPayload);
        })
    });
    assert!(!task.is_completed());
    source.try_set_result(());
    assert_eq!(
        wait(task.observe()),
        Err(TaskError::fault("non-string panic payload"))
    );
    assert!(task.is_faulted());
    assert_eq!(
        *wait(scheduler.spawn(async { 7 }).task().observe()).unwrap(),
        7
    );
}

fn assert_batch_fault(workers: usize) {
    let scheduler = scheduler(workers);
    let failure = wait(scheduler.map_owned(vec![1, 2], |value| {
        if value == 1 {
            std::panic::panic_any(PanickingFaultPayload);
        }
        Ok(value)
    }));
    assert_eq!(failure, Err(TaskError::fault("non-string panic payload")));
    assert_eq!(
        wait(scheduler.map_owned(vec![3, 4], Ok)).unwrap(),
        vec![3, 4]
    );
}

#[test]
fn direct_owned_batch_keeps_original_fault() {
    assert_batch_fault(1);
}

#[test]
fn parallel_owned_batch_keeps_original_fault() {
    assert_batch_fault(2);
}

#[test]
fn task_run_uses_entered_pool_without_eager_caller_execution() {
    let calls = Arc::new(AtomicUsize::new(0));
    let absent = {
        let calls = Arc::clone(&calls);
        Task::run(move || calls.fetch_add(1, Ordering::SeqCst))
    };
    assert!(absent.is_faulted());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let pool = scheduler(2);
    let caller = thread::current().id();
    let worker_ids = Arc::new(Mutex::new(HashSet::new()));
    let (started, observed) = std::sync::mpsc::channel();
    let tasks = pool.with_context(|| {
        (0..64)
            .map(|n| {
                let started = started.clone();
                let worker_ids = Arc::clone(&worker_ids);
                let calls = Arc::clone(&calls);
                Task::run(move || {
                    let current = thread::current().id();
                    assert_ne!(current, caller);
                    worker_ids.lock().insert(current);
                    calls.fetch_add(1, Ordering::SeqCst);
                    started.send(n).unwrap();
                    n * 2
                })
            })
            .collect::<Vec<_>>()
    });
    // Every job executes even without an observer.
    for _ in 0..tasks.len() {
        observed.recv_timeout(Duration::from_secs(8)).unwrap();
    }
    for (n, task) in tasks.iter().enumerate() {
        assert_eq!(*wait(task.observe()).unwrap(), n * 2);
        assert_eq!(*wait(task.observe()).unwrap(), n * 2);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 64);
    assert!(!worker_ids.lock().is_empty());
    assert!(worker_ids.lock().len() <= 2);
    let failed = pool.with_context(|| Task::<i32>::run(|| panic!("pool failure")));
    assert!(wait(failed.observe()).is_err());
    assert!(failed.is_faulted());
}

#[test]
fn host_lifecycle_drives_timers_and_joins_pending_and_blocking_work() {
    let mut scheduler = scheduler(1);
    // Real timer and one worker, driven by the host rather than a busy loop.
    let result = scheduler
        .block_on(async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            42
        })
        .unwrap();
    assert_eq!(result, 42);
    // A nested block attempt reports a recoverable error and leaves the pool alive.
    assert!(
        scheduler
            .with_context(|| scheduler.block_on(async { 1 }))
            .is_err()
    );
    let pending = scheduler.spawn(pending::<()>()).task();

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let finished = Arc::new(AtomicUsize::new(0));
    scheduler.with_context(|| {
        let marker = finished.clone();
        tokio::task::spawn_blocking(move || {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            marker.fetch_add(1, Ordering::SeqCst);
        });
    });
    started_rx.recv_timeout(Duration::from_secs(8)).unwrap();
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(10));
        release_tx.send(()).unwrap();
    });
    scheduler.shutdown_join().unwrap();
    release.join().unwrap();
    assert_eq!(finished.load(Ordering::SeqCst), 1);
    assert_eq!(wait(pending.observe()), Err(TaskError::Cancelled));
    assert!(scheduler.block_on(async { 2 }).is_err());
    scheduler.shutdown_join().unwrap();
}

#[test]
fn nested_join_refuses_without_taking_target_pool() {
    let caller = scheduler(1);
    let mut target = scheduler(1);
    caller.with_context(|| {
        assert!(target.shutdown_join().is_err());
    });
    assert_eq!(target.block_on(async { 7 }).unwrap(), 7);
    assert!(
        target
            .block_on(async { panic!("lifecycle failure") })
            .is_err()
    );
    assert_eq!(target.block_on(async { 8 }).unwrap(), 8);
    target.shutdown_join().unwrap();
    target.shutdown_join().unwrap();
}
