use super::*;

struct Buffered {
    gate: Task<()>,
    entered: std::sync::mpsc::Sender<Vec<i32>>,
    staged: Vec<i32>,
    durable: Arc<Mutex<Vec<i32>>>,
}

impl LogTarget for Buffered {
    async fn write_batch(&mut self, entries: &[LogEvent]) -> Result<(), TaskError> {
        self.staged.extend(entries.iter().map(|e| e.event_id.id));
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), TaskError> {
        self.entered
            .send(self.staged.clone())
            .map_err(|_| TaskError::fault("test observer gone"))?;
        self.gate.observe().await?;
        self.durable.lock().append(&mut self.staged);
        Ok(())
    }
}

#[test]
fn buffered_target_flush_is_an_ordered_worker_barrier() {
    let scheduler = scheduler();
    let gate = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let durable = Arc::new(Mutex::new(Vec::new()));
    let log = QueuedLogger::new(
        &scheduler,
        Buffered {
            gate: gate.task(),
            entered,
            staged: Vec::new(),
            durable: Arc::clone(&durable),
        },
        size(16),
        size(4),
    )
    .unwrap();
    // An empty barrier also commits the target's previously buffered I/O.
    let flush = log.flush();
    assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), []);
    assert_eq!(log.try_log(event(1)), QueueWrite::Accepted);
    let next = log.flush();
    assert!(durable.lock().is_empty());
    assert!(!log.completion().is_completed());
    gate.try_set_result(());
    wait(flush).unwrap();
    assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), [1]);
    wait(next).unwrap();
    assert_eq!(*durable.lock(), [1]);
    assert_eq!(log.try_log(event(2)), QueueWrite::Accepted);
    wait(log.shutdown().observe()).unwrap();
    assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), [2]);
    assert_eq!(*durable.lock(), [1, 2]);
}

#[test]
fn failed_target_flush_propagates_through_barrier_and_shutdown() {
    let scheduler = scheduler();
    let gate = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let durable = Arc::new(Mutex::new(Vec::new()));
    let log = QueuedLogger::new(
        &scheduler,
        Buffered {
            gate: gate.task(),
            entered,
            staged: Vec::new(),
            durable,
        },
        size(16),
        size(4),
    )
    .unwrap();
    assert_eq!(log.try_log(event(10)), QueueWrite::Accepted);
    let barrier = log.flush();
    assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), [10]);
    let later = log.flush();
    let error = TaskError::fault("target flush failed");
    gate.try_set_error(error.clone());
    assert_eq!(wait(barrier), Err(error.clone()));
    assert_eq!(wait(later), Err(error.clone()));
    assert_eq!(wait(log.shutdown().observe()), Err(error));
    assert_eq!(log.pending_count(), 0);
}

#[test]
fn shutdown_without_explicit_barrier_reports_failed_final_target_flush() {
    let scheduler = scheduler();
    let gate = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let logger = QueuedLogger::new(
        &scheduler,
        Buffered {
            gate: gate.task(),
            entered,
            staged: Vec::new(),
            durable: Arc::new(Mutex::new(Vec::new())),
        },
        size(16),
        size(4),
    )
    .unwrap();
    assert_eq!(logger.try_log(event(3)), QueueWrite::Accepted);
    let closing = logger.shutdown();
    assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), [3]);
    assert!(!closing.is_completed());
    let error = TaskError::fault("final flush failed");
    gate.try_set_error(error.clone());
    assert_eq!(wait(closing.observe()), Err(error.clone()));
    assert_eq!(wait(logger.flush()), Err(error));
}

struct PanickingFlushObserver(std::sync::mpsc::Sender<()>, bool);

struct PanicOnDrop;

impl Drop for PanicOnDrop {
    fn drop(&mut self) {
        panic!("flush observer panic payload destructor");
    }
}

impl Wake for PanickingFlushObserver {
    fn wake(self: Arc<Self>) {
        self.0.send(()).unwrap();
        if self.1 {
            std::panic::panic_any(PanicOnDrop);
        }
        panic!("flush observer wake");
    }
}

#[test]
fn panicking_flush_observer_does_not_fault_the_target_or_discard_accepted_events() {
    for panicking_payload in [false, true] {
        let scheduler = scheduler();
        let gate = TaskCompletionSource::new();
        let (entered, observed) = std::sync::mpsc::channel();
        let durable = Arc::new(Mutex::new(Vec::new()));
        let log = QueuedLogger::new(
            &scheduler,
            Buffered {
                gate: gate.task(),
                entered,
                staged: Vec::new(),
                durable: Arc::clone(&durable),
            },
            size(16),
            size(4),
        )
        .unwrap();

        assert_eq!(log.try_log(event(1)), QueueWrite::Accepted);
        let mut barrier = pin!(log.flush());
        assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), [1]);
        let (wake_attempted, wake_observed) = std::sync::mpsc::channel();
        let waker = Waker::from(Arc::new(PanickingFlushObserver(
            wake_attempted,
            panicking_payload,
        )));
        assert!(
            barrier
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending()
        );
        assert_eq!(log.try_log(event(2)), QueueWrite::Accepted);
        let later = log.flush();
        gate.try_set_result(());
        wake_observed.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(wait(barrier), Ok(()));
        assert_eq!(wait(later), Ok(()));
        assert_eq!(observed.recv_timeout(Duration::from_secs(2)).unwrap(), [2]);
        assert_eq!(log.try_log(event(3)), QueueWrite::Accepted);
        assert!(wait(log.shutdown().observe()).is_ok());
        assert_eq!(*durable.lock(), [1, 2, 3]);
        assert_eq!(log.pending_count(), 0);
    }
}
