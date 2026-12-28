use std::{
    future::Future,
    num::NonZeroUsize,
    pin::pin,
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};
use yog_logging::{
    Level,
    queued::{EventId, LogEvent, LogTarget, QueueWrite, QueuedLogger},
};
use yog_script_runtime::{
    DriverPlan, Scheduler, SchedulerPlan, Task, TaskCompletionSource, TaskError,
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
        if let Poll::Ready(value) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return value;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "logging observer did not resume");
        thread::park_timeout(remaining);
    }
}

fn size(value: usize) -> NonZeroUsize {
    NonZeroUsize::new(value).unwrap()
}
fn scheduler() -> Scheduler {
    Scheduler::from_plan(SchedulerPlan::new(size(2), DriverPlan::Compute)).unwrap()
}

fn event(id: i32) -> LogEvent {
    LogEvent {
        level: Level::Info,
        category: "test".into(),
        event_id: EventId {
            id,
            name: Some("event".into()),
        },
        message: id.to_string(),
        error: None,
    }
}

struct Recording {
    first: Task<()>,
    tail: Task<()>,
    entered: std::sync::mpsc::Sender<i32>,
    batches: Arc<Mutex<Vec<Vec<i32>>>>,
}

impl LogTarget for Recording {
    async fn write_batch(&mut self, entries: &[LogEvent]) -> Result<(), TaskError> {
        let id = entries[0].event_id.id;
        self.entered
            .send(id)
            .map_err(|_| TaskError::fault("test observer gone"))?;
        match id {
            0 => {
                self.first.observe().await?;
            }
            9 => {
                self.tail.observe().await?;
            }
            _ => {}
        }
        self.batches
            .lock()
            .push(entries.iter().map(|event| event.event_id.id).collect());
        Ok(())
    }
}

#[test]
fn batches_preserve_order_and_flush_does_not_wait_for_later_target_io() {
    let scheduler = scheduler();
    let first = TaskCompletionSource::new();
    let tail = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let batches = Arc::new(Mutex::new(Vec::new()));
    let target = Recording {
        first: first.task(),
        tail: tail.task(),
        entered,
        batches: Arc::clone(&batches),
    };
    let logger = QueuedLogger::new(&scheduler, target, size(16), size(4)).unwrap();
    assert_eq!(logger.try_log(event(0)), QueueWrite::Accepted);
    assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), 0);
    for id in 1..7 {
        assert_eq!(logger.try_log(event(id)), QueueWrite::Accepted);
    }
    let flushed = logger.flush(); // the marker is placed before this future is polled
    for id in [9, 10] {
        assert_eq!(logger.try_log(event(id)), QueueWrite::Accepted);
    }
    let after_tail = logger.flush();
    first.try_set_result(());
    wait(flushed).unwrap();
    assert_eq!(*batches.lock(), [vec![0], vec![1, 2, 3, 4], vec![5, 6]]);
    assert_eq!(logger.pending_count(), 2);
    let closing = logger.shutdown();
    assert!(!closing.is_completed());
    assert_eq!(
        logger.try_log_with(|| panic!("closed formatter")),
        QueueWrite::Closed
    );
    tail.try_set_result(());
    wait(after_tail).unwrap();
    wait(closing.observe()).unwrap();
    wait(logger.flush()).unwrap();
    assert_eq!(
        *batches.lock(),
        [vec![0], vec![1, 2, 3, 4], vec![5, 6], vec![9, 10]]
    );
    assert_eq!(logger.pending_count(), 0);
    assert_eq!(logger.dropped_count(), 0);
}

#[test]
fn concurrent_capacity_includes_in_flight_and_refuses_before_formatting() {
    let scheduler = scheduler();
    let first = TaskCompletionSource::new();
    let tail = TaskCompletionSource::new();
    tail.try_set_result(());
    let (entered, observed) = std::sync::mpsc::channel();
    let batches = Arc::new(Mutex::new(Vec::new()));
    let logger = QueuedLogger::new(
        &scheduler,
        Recording {
            first: first.task(),
            tail: tail.task(),
            entered,
            batches: Arc::clone(&batches),
        },
        size(257),
        size(32),
    )
    .unwrap();
    // Panicking formatters release their reservation without touching the worker.
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            logger.try_log_with(|| panic!("formatter"));
        }))
        .is_err()
    );
    assert_eq!(logger.pending_count(), 0);
    assert_eq!(logger.try_log(event(0)), QueueWrite::Accepted);
    assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), 0);
    let formatted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    thread::scope(|scope| {
        for worker in 0..8 {
            let logger = logger.clone();
            let formatted = Arc::clone(&formatted);
            scope.spawn(move || {
                for n in 0..125 {
                    let result = logger.try_log_with(|| {
                        formatted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        event(1000 + worker * 125 + n)
                    });
                    assert!(matches!(result, QueueWrite::Accepted | QueueWrite::Full));
                }
            });
        }
    });
    assert_eq!(formatted.load(std::sync::atomic::Ordering::Relaxed), 256);
    assert_eq!(logger.pending_count(), 257);
    assert_eq!(logger.dropped_count(), 744);
    let flushed = logger.flush();
    first.try_set_result(());
    wait(flushed).unwrap();
    assert_eq!(logger.pending_count(), 0);
    let logs = batches.lock();
    assert_eq!(logs.len(), 9);
    assert_eq!(logs.iter().map(Vec::len).sum::<usize>(), 257);
    assert_eq!(
        logs.iter()
            .flatten()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        257
    );
    drop(logs);
    assert_eq!(logger.try_log(event(3000)), QueueWrite::Accepted);
    wait(logger.shutdown().observe()).unwrap();
    assert_eq!(logger.pending_count(), 0);
    assert_eq!(logger.dropped_count(), 744);
}

struct Failing {
    started: std::sync::mpsc::Sender<()>,
    gate: Task<()>,
    error: TaskError,
}

impl LogTarget for Failing {
    async fn write_batch(&mut self, _: &[LogEvent]) -> Result<(), TaskError> {
        self.started
            .send(())
            .map_err(|_| TaskError::fault("test observer gone"))?;
        self.gate.observe().await?;
        Err(self.error.clone())
    }
}

#[test]
fn failed_or_cancelled_worker_wakes_flush_and_shutdown_with_original_outcome() {
    for error in [TaskError::fault("target failed"), TaskError::Cancelled] {
        let scheduler = scheduler();
        let gate = TaskCompletionSource::new();
        let (started, observed) = std::sync::mpsc::channel();
        let logger = QueuedLogger::new(
            &scheduler,
            Failing {
                started,
                gate: gate.task(),
                error: error.clone(),
            },
            size(32),
            size(4),
        )
        .unwrap();
        assert_eq!(logger.try_log(event(1)), QueueWrite::Accepted);
        observed.recv_timeout(Duration::from_secs(2)).unwrap();
        for id in 2..12 {
            assert_eq!(logger.try_log(event(id)), QueueWrite::Accepted);
        }
        let flushed = logger.flush();
        let closing = logger.shutdown();
        assert!(!closing.is_completed());
        gate.try_set_result(());
        assert_eq!(wait(flushed), Err(error.clone()));
        assert_eq!(wait(closing.observe()), Err(error.clone()));
        assert_eq!(wait(logger.flush()), Err(error));
        assert_eq!(logger.pending_count(), 0);
        assert_eq!(logger.try_log(event(99)), QueueWrite::Closed);
    }
}

#[test]
fn aborting_the_scheduler_releases_all_reservations_and_waiters() {
    let scheduler = scheduler();
    let gate = TaskCompletionSource::new();
    let (started, observed) = std::sync::mpsc::channel();
    let logger = QueuedLogger::new(
        &scheduler,
        Failing {
            started,
            gate: gate.task(),
            error: TaskError::fault("unused"),
        },
        size(4),
        size(2),
    )
    .unwrap();
    assert_eq!(logger.try_log(event(1)), QueueWrite::Accepted);
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(logger.try_log(event(2)), QueueWrite::Accepted);
    let pending = logger.flush();
    scheduler.shutdown(Duration::from_secs(1));
    assert_eq!(wait(pending), Err(TaskError::Cancelled));
    assert_eq!(wait(logger.shutdown().observe()), Err(TaskError::Cancelled));
    assert_eq!(logger.pending_count(), 0);
}

struct Counting(Arc<std::sync::atomic::AtomicUsize>);

impl LogTarget for Counting {
    async fn write_batch(&mut self, entries: &[LogEvent]) -> Result<(), TaskError> {
        self.0
            .fetch_add(entries.len(), std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
}

#[test]
fn concurrent_shutdown_drains_every_successful_send_and_last_drop_closes() {
    let scheduler = scheduler();
    let written = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let logger = QueuedLogger::new(
        &scheduler,
        Counting(Arc::clone(&written)),
        size(128),
        size(16),
    )
    .unwrap();
    assert_eq!(logger.try_log(event(0)), QueueWrite::Accepted);
    accepted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let barrier = Arc::new(std::sync::Barrier::new(9));
    thread::scope(|scope| {
        for _ in 0..8 {
            let logger = logger.clone();
            let accepted = Arc::clone(&accepted);
            let barrier = Arc::clone(&barrier);
            scope.spawn(move || {
                barrier.wait();
                for id in 1..1000 {
                    if logger.try_log(event(id)) == QueueWrite::Accepted {
                        accepted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
        barrier.wait();
        logger.shutdown();
    });
    wait(logger.shutdown().observe()).unwrap();
    assert_eq!(
        written.load(std::sync::atomic::Ordering::Relaxed),
        accepted.load(std::sync::atomic::Ordering::Relaxed)
    );
    assert_eq!(logger.pending_count(), 0);

    let logger =
        QueuedLogger::new(&scheduler, Counting(Arc::clone(&written)), size(2), size(1)).unwrap();
    assert_eq!(logger.try_log(event(1)), QueueWrite::Accepted);
    let ended = logger.completion();
    drop(logger);
    wait(ended.observe()).unwrap();
}

#[path = "queued/races.rs"]
mod races;

#[test]
fn event_identity_and_configuration_match_the_contract() {
    let a = EventId {
        id: 8,
        name: Some("first".into()),
    };
    let b = EventId {
        id: 8,
        name: Some("second".into()),
    };
    assert_eq!(a, b);
    assert_eq!(std::collections::HashSet::from([a, b]).len(), 1);
    let scheduler = scheduler();
    let result = QueuedLogger::new(
        &scheduler,
        Counting(Arc::new(std::sync::atomic::AtomicUsize::new(0))),
        size(1),
        size(2),
    );
    assert!(matches!(result, Err(yog_logging::queued::QueueConfigError)));
}

#[path = "queued/filters.rs"]
mod filters;

#[path = "queued/structured.rs"]
mod structured;

#[path = "queued/target_flush.rs"]
mod target_flush;

#[path = "queued/reentrant_target.rs"]
mod reentrant_target;
