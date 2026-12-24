use super::*;

struct BarrierFailure {
    first: Task<()>,
    second: Task<()>,
    entered: std::sync::mpsc::Sender<usize>,
    panic: bool,
}

impl LogTarget for BarrierFailure {
    async fn write_batch(&mut self, entries: &[LogEvent]) -> Result<(), TaskError> {
        self.entered
            .send(entries.len())
            .map_err(|_| TaskError::fault("test observer gone"))?;
        if entries[0].event_id.id == 0 {
            self.first.observe().await?;
            return Ok(());
        }
        self.second.observe().await?;
        assert!(!self.panic, "sink unwind");
        Err(TaskError::fault("sink failure"))
    }
}

#[test]
fn failure_after_consuming_a_barrier_cannot_acknowledge_it() {
    for panic in [false, true] {
        let scheduler = scheduler();
        let first = TaskCompletionSource::new();
        let second = TaskCompletionSource::new();
        let (entered, observed) = std::sync::mpsc::channel();
        let logger = QueuedLogger::new(
            &scheduler,
            BarrierFailure {
                first: first.task(),
                second: second.task(),
                entered,
                panic,
            },
            size(16),
            size(8),
        )
        .unwrap();
        assert_eq!(logger.try_log(event(0)), QueueWrite::Accepted);
        assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
        assert_eq!(logger.try_log(event(1)), QueueWrite::Accepted);
        assert_eq!(logger.try_log(event(2)), QueueWrite::Accepted);
        let barrier = logger.flush();
        assert_eq!(logger.try_log(event(99)), QueueWrite::Accepted);
        let later = logger.flush();
        first.try_set_result(());
        assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), 2);
        // The worker has removed the flush marker, but the batch still owns it.
        assert_eq!(logger.pending_count(), 3);
        second.try_set_result(());
        let error = TaskError::fault(if panic { "sink unwind" } else { "sink failure" });
        assert_eq!(wait(barrier), Err(error.clone()));
        assert_eq!(wait(later), Err(error.clone()));
        assert_eq!(wait(logger.shutdown().observe()), Err(error));
        assert_eq!(logger.pending_count(), 0);
    }
}

#[test]
fn producer_already_formatting_when_close_is_requested_is_either_drained_or_refused() {
    for worker_closes_first in [false, true] {
        let scheduler = scheduler();
        let first = TaskCompletionSource::new();
        let tail = TaskCompletionSource::new();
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
            size(8),
            size(4),
        )
        .unwrap();
        assert_eq!(logger.try_log(event(0)), QueueWrite::Accepted);
        observed.recv_timeout(Duration::from_secs(2)).unwrap();
        let (formatting, started) = std::sync::mpsc::channel();
        let (release, gate) = std::sync::mpsc::channel();
        let clone = logger.clone();
        let producer = thread::spawn(move || {
            clone.try_log_with(|| {
                formatting.send(()).unwrap();
                gate.recv_timeout(Duration::from_secs(2)).unwrap();
                event(1)
            })
        });
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let closing = logger.shutdown();
        if worker_closes_first {
            first.try_set_result(());
            wait(closing.observe()).unwrap();
            release.send(()).unwrap();
            assert_eq!(producer.join().unwrap(), QueueWrite::Closed);
            assert_eq!(*batches.lock(), [vec![0]]);
        } else {
            // The producer began before close, and its send succeeds
            // after the close marker. The receiver drains it before exiting.
            release.send(()).unwrap();
            assert_eq!(producer.join().unwrap(), QueueWrite::Accepted);
            first.try_set_result(());
            wait(closing.observe()).unwrap();
            assert_eq!(*batches.lock(), [vec![0], vec![1]]);
        }
        assert_eq!(logger.pending_count(), 0);
    }
}

#[test]
#[ignore = "local producer benchmark, run in release on one CPU"]
fn local_admission_cost() {
    const EVENTS: i32 = 4096;
    let scheduler = scheduler();
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    let mut eager = Vec::new();
    for _ in 0..9 {
        let first = TaskCompletionSource::new();
        let tail = TaskCompletionSource::new();
        let (entered, observed) = std::sync::mpsc::channel();
        let batches = Arc::new(Mutex::new(Vec::new()));
        let logger = QueuedLogger::new(
            &scheduler,
            Recording {
                first: first.task(),
                tail: tail.task(),
                entered,
                batches,
            },
            size(EVENTS as usize + 1),
            size(64),
        )
        .unwrap();
        assert_eq!(logger.try_log(event(0)), QueueWrite::Accepted);
        observed.recv_timeout(Duration::from_secs(2)).unwrap();
        let start = Instant::now();
        for id in 1..=EVENTS {
            assert_eq!(
                std::hint::black_box(&logger).try_log_with(|| event(id + 1000)),
                QueueWrite::Accepted
            );
        }
        accepted.push(start.elapsed().as_nanos() as f64 / f64::from(EVENTS));
        let start = Instant::now();
        for _ in 0..EVENTS {
            assert_eq!(
                std::hint::black_box(&logger).try_log_with(|| panic!("full format")),
                QueueWrite::Full
            );
        }
        rejected.push(start.elapsed().as_nanos() as f64 / f64::from(EVENTS));
        let start = Instant::now();
        for id in 1..=EVENTS {
            assert_eq!(
                std::hint::black_box(&logger).try_log(std::hint::black_box(event(id + 1000))),
                QueueWrite::Full
            );
        }
        eager.push(start.elapsed().as_nanos() as f64 / f64::from(EVENTS));
        first.try_set_result(());
        wait(logger.shutdown().observe()).unwrap();
        assert_eq!(logger.pending_count(), 0);
    }
    accepted.sort_by(f64::total_cmp);
    rejected.sort_by(f64::total_cmp);
    eager.sort_by(f64::total_cmp);
    eprintln!(
        "accepted (owned message formatting): {:.2} ns/event; full lazy: {:.2} ns/event; full eager: {:.2} ns/event",
        accepted[4], rejected[4], eager[4]
    );
}
