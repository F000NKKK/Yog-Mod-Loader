use std::{
    future::Future,
    num::NonZeroUsize,
    pin::Pin,
    task::{Context, Poll, Waker},
    thread,
    time::{Duration, Instant},
};

use yog_script_runtime::{
    CancellationToken, CancellationTokenSource, DriverPlan, Scheduler, SchedulerPlan, Task,
    TaskError, TaskStatus, TimeSpan,
};

fn scheduler(drivers: DriverPlan) -> Scheduler {
    Scheduler::from_plan(SchedulerPlan::new(NonZeroUsize::new(2).unwrap(), drivers)).unwrap()
}

fn eventually(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !condition() {
        assert!(Instant::now() < deadline, "timer did not settle");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn timer_starts_without_an_observer_and_has_repeatable_results() {
    let runtime = scheduler(DriverPlan::Timers);
    let before = Instant::now();
    let task = runtime.with_context(|| Task::start_delay(Duration::from_millis(30)));
    let mut observer = task.observe();
    // An unusually delayed test thread may already see completion.
    let _ = Pin::new(&mut observer).poll(&mut Context::from_waker(Waker::noop()));
    drop(observer);
    eventually(|| task.is_completed());
    assert!(before.elapsed() >= Duration::from_millis(29));
    assert!(task.is_completed_successfully());
    for _ in 0..2 {
        assert!(matches!(
            Pin::new(&mut task.observe()).poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Ok(_))
        ));
    }
}

#[test]
fn abandoned_handles_do_not_cancel_the_timer_but_sources_do() {
    let runtime = scheduler(DriverPlan::Timers);
    let source = CancellationTokenSource::new();
    let metrics = || {
        runtime.with_context(|| {
            tokio::runtime::Handle::current()
                .metrics()
                .num_alive_tasks()
        })
    };
    let baseline = metrics();
    for _ in 0..256 {
        let task = runtime.with_context(|| {
            Task::start_cancellable_delay(Duration::from_secs(60), &source.token())
        });
        assert!(!task.is_completed());
    }
    assert_eq!(metrics(), baseline + 256);
    source.cancel();
    eventually(|| metrics() == baseline);
}

#[test]
fn validation_and_pre_cancellation_do_not_schedule_any_timer() {
    let source = CancellationTokenSource::new();
    source.cancel();
    for invalid in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e15] {
        assert!(Task::start_cancellable_seconds(invalid, &source.token()).is_err());
    }
    for ticks in [-1, i64::MAX] {
        assert!(
            Task::start_cancellable_time_span(TimeSpan::from_ticks(ticks), &source.token())
                .is_err()
        );
    }
    let runtime = scheduler(DriverPlan::Timers);
    let task = runtime
        .with_context(|| Task::start_cancellable_delay(Duration::from_secs(60), &source.token()));
    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert_eq!(
        runtime.with_context(|| tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks()),
        0
    );
    assert_eq!(
        Task::start_delay(Duration::ZERO).status(),
        TaskStatus::Faulted
    );
    let compute = scheduler(DriverPlan::Compute);
    assert_eq!(
        compute
            .with_context(|| Task::start_delay(Duration::ZERO))
            .status(),
        TaskStatus::Faulted
    );
}

#[test]
fn shutdown_of_an_observing_scheduler_does_not_cancel_a_foreign_timer() {
    let owner = scheduler(DriverPlan::Timers);
    let observer = scheduler(DriverPlan::Compute);
    let source = CancellationTokenSource::new();
    let timer = owner
        .with_context(|| Task::start_cancellable_delay(Duration::from_secs(60), &source.token()));
    let observed = observer
        .spawn_fallible({
            let timer = timer.clone();
            async move {
                timer.observe().await?;
                Ok(())
            }
        })
        .task();
    observer.shutdown(Duration::from_secs(1));
    eventually(|| observed.is_completed());
    assert_eq!(observed.result().unwrap(), Err(TaskError::Cancelled));
    assert!(!timer.is_completed());
    source.cancel();
    eventually(|| timer.is_completed());
    assert_eq!(timer.result().unwrap(), Err(TaskError::Cancelled));
    let pending = owner.with_context(|| {
        Task::start_cancellable_delay(Duration::from_secs(60), &CancellationToken::none())
    });
    owner.shutdown(Duration::from_secs(1));
    eventually(|| pending.is_completed());
    assert_eq!(pending.result().unwrap(), Err(TaskError::Cancelled));
}

#[test]
fn racing_expiry_and_cancellation_settle_once() {
    let runtime = scheduler(DriverPlan::Timers);
    let mut tasks = Vec::new();
    for index in 0..128 {
        let source = CancellationTokenSource::new();
        let token = source.token();
        let task = runtime.with_context(|| {
            Task::start_cancellable_delay(Duration::from_millis(index % 3), &token)
        });
        runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(index % 2)).await;
            source.cancel();
        });
        tasks.push(task);
    }
    eventually(|| tasks.iter().all(Task::is_completed));
    for task in tasks {
        let first = task.result().unwrap();
        assert!(first.is_ok() || first == Err(TaskError::Cancelled));
        assert_eq!(task.result().unwrap(), first);
    }
}

#[test]
fn materialized_delay_cancels_before_any_worker_can_poll_it() {
    use std::sync::mpsc;

    let runtime = scheduler(DriverPlan::Timers);
    let (entered, ready) = mpsc::channel();
    let mut releases = Vec::new();
    for _ in 0..2 {
        let entered = entered.clone();
        let (release, wait) = mpsc::channel::<()>();
        releases.push(release);
        runtime.spawn(async move {
            entered.send(()).unwrap();
            let _ = wait.recv();
        });
    }
    for _ in 0..2 {
        ready.recv_timeout(Duration::from_secs(8)).unwrap();
    }
    let source = CancellationTokenSource::new();
    let task = runtime
        .with_context(|| Task::start_cancellable_delay(Duration::from_secs(60), &source.token()));
    let was_pending = task.status();
    source.cancel();
    let cancelled_immediately = task.status();
    let outcome_immediately = task.result();
    drop(releases);
    assert_eq!(was_pending, TaskStatus::Pending);
    assert_eq!(cancelled_immediately, TaskStatus::Cancelled);
    assert_eq!(outcome_immediately, Some(Err(TaskError::Cancelled)));
    eventually(|| task.is_completed());
}
