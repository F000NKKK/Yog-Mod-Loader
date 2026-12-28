use super::*;

struct Reentrant {
    owner: Arc<Mutex<Option<QueuedLogger>>>,
    entered: std::sync::mpsc::Sender<()>,
    resume: Task<()>,
    finished: std::sync::mpsc::Sender<Result<(), TaskError>>,
}

impl LogTarget for Reentrant {
    async fn write_batch(&mut self, _: &[LogEvent]) -> Result<(), TaskError> {
        let mut pending = pin!(self.resume.observe());
        let mut signalled = false;
        std::future::poll_fn(|cx| match pending.as_mut().poll(cx) {
            Poll::Pending => {
                if !signalled {
                    self.entered.send(()).unwrap();
                    signalled = true;
                }
                Poll::Pending
            }
            ready => ready,
        })
        .await?;
        let logger = self.owner.lock().as_ref().unwrap().clone();
        let result = logger.flush().await;
        self.finished.send(result).unwrap();
        Ok(())
    }
}

#[test]
fn own_target_flush_fails_instead_of_waiting_for_itself_after_await() {
    let scheduler = scheduler();
    let owner = Arc::new(Mutex::new(None));
    let resume = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let (finished, result) = std::sync::mpsc::channel();
    let logger = QueuedLogger::new(
        &scheduler,
        Reentrant {
            owner: Arc::clone(&owner),
            entered,
            resume: resume.task(),
            finished,
        },
        size(4),
        size(2),
    )
    .unwrap();
    *owner.lock() = Some(logger.clone());
    assert_eq!(logger.try_log(event(1)), QueueWrite::Accepted);
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    let external = logger.flush();
    resume.try_set_result(());
    let outcome = result.recv_timeout(Duration::from_secs(2));
    if outcome.is_err() {
        owner.lock().take();
        scheduler.shutdown(Duration::from_secs(1));
        panic!("own target flush deadlocked after an actual suspended continuation");
    }
    assert_eq!(
        outcome.unwrap(),
        Err(TaskError::fault(
            "a target cannot wait on its own queued logger"
        ))
    );
    wait(external).unwrap();
    owner.lock().take();
    wait(logger.shutdown().observe()).unwrap();
}

fn reentry_error() -> TaskError {
    TaskError::fault("a target cannot wait on its own queued logger")
}

struct SyncTarget {
    owner: Arc<Mutex<Option<QueuedLogger<std::cell::Cell<i32>>>>>,
    written: Arc<Mutex<Vec<i32>>>,
}

impl LogTarget<std::cell::Cell<i32>> for SyncTarget {
    fn write_batch(
        &mut self,
        entries: &[std::cell::Cell<i32>],
    ) -> impl Future<Output = Result<(), TaskError>> + Send {
        // This runs before the returned future exists. The Send but !Sync
        // event is consumed synchronously, preserving the original API bound.
        let logger = self.owner.lock().as_ref().unwrap().clone();
        let closed = logger.shutdown();
        let completed = logger.completion();
        assert!(closed.is_completed() && completed.is_completed());
        self.written
            .lock()
            .extend(entries.iter().map(std::cell::Cell::get));
        async move {
            assert_eq!(closed.observe().await, Err(reentry_error()));
            assert_eq!(completed.observe().await, Err(reentry_error()));
            Ok(())
        }
    }
}

#[test]
fn synchronous_creation_rejects_shutdown_and_completion_without_closing_admission() {
    let scheduler = scheduler();
    let owner = Arc::new(Mutex::new(None));
    let written = Arc::new(Mutex::new(Vec::new()));
    let log = QueuedLogger::new(
        &scheduler,
        SyncTarget {
            owner: Arc::clone(&owner),
            written: Arc::clone(&written),
        },
        size(4),
        size(2),
    )
    .unwrap();
    *owner.lock() = Some(log.clone());
    assert_eq!(log.try_log(std::cell::Cell::new(1)), QueueWrite::Accepted);
    wait(log.flush()).unwrap();
    assert_eq!(log.try_log(std::cell::Cell::new(2)), QueueWrite::Accepted);
    wait(log.flush()).unwrap();
    assert_eq!(*written.lock(), [1, 2]);
    assert_eq!(log.pending_count(), 0);
    assert_eq!(log.dropped_count(), 0);
    owner.lock().take();
    wait(log.shutdown().observe()).unwrap();
}

struct FlushTarget {
    owner: Arc<Mutex<Option<QueuedLogger>>>,
    other: QueuedLogger,
    observed: Arc<Mutex<Vec<usize>>>,
}

impl LogTarget for FlushTarget {
    async fn write_batch(&mut self, _: &[LogEvent]) -> Result<(), TaskError> {
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), TaskError> {
        let own = self.owner.lock().as_ref().unwrap().clone();
        assert_eq!(own.flush().await, Err(reentry_error()));
        assert_eq!(own.shutdown().observe().await, Err(reentry_error()));
        assert_eq!(own.completion().observe().await, Err(reentry_error()));
        assert_eq!(self.other.try_log(event(3)), QueueWrite::Accepted);
        self.other.flush().await?;
        self.observed.lock().push(self.other.pending_count());
        Ok(())
    }
}

#[test]
fn target_flush_and_final_drain_guard_only_the_same_queue() {
    let scheduler = scheduler();
    let owner = Arc::new(Mutex::new(None));
    let observed = Arc::new(Mutex::new(Vec::new()));
    let written = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let other =
        QueuedLogger::new(&scheduler, Counting(Arc::clone(&written)), size(4), size(1)).unwrap();
    let log = QueuedLogger::new(
        &scheduler,
        FlushTarget {
            owner: Arc::clone(&owner),
            other: other.clone(),
            observed: Arc::clone(&observed),
        },
        size(4),
        size(1),
    )
    .unwrap();
    *owner.lock() = Some(log.clone());
    wait(log.flush()).unwrap();
    assert_eq!(log.try_log(event(4)), QueueWrite::Accepted);
    wait(log.shutdown().observe()).unwrap();
    owner.lock().take();
    wait(other.shutdown().observe()).unwrap();
    assert_eq!(*observed.lock(), [0, 0]);
    assert_eq!(written.load(std::sync::atomic::Ordering::Relaxed), 2);
}

type Barrier = std::pin::Pin<Box<dyn Future<Output = Result<(), TaskError>> + Send>>;

struct MovedBarrier {
    owner: Arc<Mutex<Option<QueuedLogger>>>,
    barrier: Arc<Mutex<Option<Barrier>>>,
    resume: Task<()>,
    entered: std::sync::mpsc::Sender<()>,
    created_inside: std::sync::mpsc::Sender<Barrier>,
}

impl LogTarget for MovedBarrier {
    async fn write_batch(&mut self, _: &[LogEvent]) -> Result<(), TaskError> {
        self.entered.send(()).unwrap();
        self.resume.observe().await?;
        let barrier = self.barrier.lock().take().unwrap();
        assert_eq!(barrier.await, Err(reentry_error()));
        let owner = self.owner.lock().as_ref().unwrap().clone();
        // Even when moved outside, a rejected creation did not enqueue
        // a marker that the target would have to wait for.
        self.created_inside.send(Box::pin(owner.flush())).unwrap();
        Ok(())
    }
}

#[test]
fn barrier_checks_both_eager_creation_and_later_poll_scope() {
    let scheduler = scheduler();
    let owner = Arc::new(Mutex::new(None));
    let barrier = Arc::new(Mutex::new(None));
    let gate = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let (created_inside, captured) = std::sync::mpsc::channel();
    let log = QueuedLogger::new(
        &scheduler,
        MovedBarrier {
            owner: Arc::clone(&owner),
            barrier: Arc::clone(&barrier),
            resume: gate.task(),
            entered,
            created_inside,
        },
        size(4),
        size(1),
    )
    .unwrap();
    *owner.lock() = Some(log.clone());
    assert_eq!(log.try_log(event(1)), QueueWrite::Accepted);
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    *barrier.lock() = Some(Box::pin(log.flush()));
    gate.try_set_result(());
    let refused = captured.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(wait(refused), Err(reentry_error()));
    owner.lock().take();
    wait(log.shutdown().observe()).unwrap();
    assert_eq!(log.pending_count(), 0);
}

struct ObserverWake {
    log: QueuedLogger,
    status: std::sync::mpsc::Sender<bool>,
}

impl Wake for ObserverWake {
    fn wake(self: Arc<Self>) {
        self.status
            .send(self.log.completion().is_completed())
            .unwrap();
    }
}

struct GatedFlush {
    gate: Task<()>,
    entered: std::sync::mpsc::Sender<()>,
}

impl LogTarget for GatedFlush {
    async fn write_batch(&mut self, _: &[LogEvent]) -> Result<(), TaskError> {
        Ok(())
    }
    async fn flush(&mut self) -> Result<(), TaskError> {
        self.entered.send(()).unwrap();
        self.gate.observe().await.map(|_| ())
    }
}

#[test]
fn successful_barrier_wakes_observer_outside_target_scope() {
    let scheduler = scheduler();
    let gate = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let log = QueuedLogger::new(
        &scheduler,
        GatedFlush {
            gate: gate.task(),
            entered,
        },
        size(4),
        size(1),
    )
    .unwrap();
    let (status, result) = std::sync::mpsc::channel();
    let waker = Waker::from(Arc::new(ObserverWake {
        log: log.clone(),
        status,
    }));
    let mut barrier = pin!(log.flush());
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(
        barrier.as_mut().poll(&mut Context::from_waker(&waker)),
        Poll::Pending
    ));
    gate.try_set_result(());
    assert!(!result.recv_timeout(Duration::from_secs(2)).unwrap());
    wait(barrier).unwrap();
    wait(log.shutdown().observe()).unwrap();
}

struct PropagateReentry(Arc<Mutex<Option<QueuedLogger>>>);

impl LogTarget for PropagateReentry {
    async fn write_batch(&mut self, _: &[LogEvent]) -> Result<(), TaskError> {
        let own = self.0.lock().as_ref().unwrap().clone();
        own.flush().await
    }
}

#[test]
fn unhandled_reentry_faults_writer_and_releases_capacity() {
    let scheduler = scheduler();
    let owner = Arc::new(Mutex::new(None));
    let log = QueuedLogger::new(
        &scheduler,
        PropagateReentry(Arc::clone(&owner)),
        size(4),
        size(2),
    )
    .unwrap();
    *owner.lock() = Some(log.clone());
    assert_eq!(log.try_log(event(1)), QueueWrite::Accepted);
    let error = reentry_error();
    assert_eq!(wait(log.flush()), Err(error.clone()));
    assert_eq!(wait(log.completion().observe()), Err(error.clone()));
    assert_eq!(wait(log.shutdown().observe()), Err(error));
    assert_eq!(log.try_log(event(2)), QueueWrite::Closed);
    assert_eq!(log.pending_count(), 0);
    owner.lock().take();
}

struct TerminalHandles {
    completion: Task<()>,
    shutdown: Task<()>,
    joined: Task<()>,
    race: Task<Task<()>>,
    joined_ready: Task<()>,
    repeated_race: Task<Task<()>>,
}

struct MovedTerminal {
    terminal: Arc<Mutex<Option<TerminalHandles>>>,
    resume: Task<()>,
    entered: std::sync::mpsc::Sender<()>,
    finished: std::sync::mpsc::Sender<()>,
}

impl LogTarget for MovedTerminal {
    async fn write_batch(&mut self, _: &[LogEvent]) -> Result<(), TaskError> {
        self.entered.send(()).unwrap();
        self.resume.observe().await?;
        let TerminalHandles {
            completion,
            shutdown,
            joined,
            race,
            joined_ready,
            repeated_race,
        } = self.terminal.lock().take().unwrap();
        // All handles were obtained by an external caller before this
        // continuation resumed. Every observation must refuse a self-wait.
        assert_eq!(completion.observe().await, Err(reentry_error()));
        assert_eq!(completion.observe_completion().await, Err(reentry_error()));
        assert_eq!(completion.observe_value().await, Err(reentry_error()));
        assert_eq!(shutdown.observe().await, Err(reentry_error()));
        assert_eq!(joined.observe().await, Err(reentry_error()));
        assert!(matches!(race.observe().await, Err(e) if e == reentry_error()));
        assert_eq!(joined_ready.observe().await, Err(reentry_error()));
        assert!(matches!(repeated_race.observe().await, Err(e) if e == reentry_error()));
        self.finished.send(()).unwrap();
        Ok(())
    }
}

#[test]
fn terminal_tasks_acquired_outside_the_target_cannot_deadlock_it() {
    let scheduler = scheduler();
    let terminal = Arc::new(Mutex::new(None));
    let resume = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let (finished, result) = std::sync::mpsc::channel();
    let log = QueuedLogger::new(
        &scheduler,
        MovedTerminal {
            terminal: Arc::clone(&terminal),
            resume: resume.task(),
            entered,
            finished,
        },
        size(4),
        size(1),
    )
    .unwrap();
    assert_eq!(log.try_log(event(1)), QueueWrite::Accepted);
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    let completion = log.completion();
    let shutdown = log.shutdown();
    assert!(!completion.is_completed() && !shutdown.is_completed());
    let joined = Task::when_all_void(std::slice::from_ref(&completion));
    let race = Task::when_any(std::slice::from_ref(&completion));
    let joined_ready = Task::when_all_void(&[
        Task::from_result(()),
        completion.clone(),
        completion.clone(),
    ]);
    let repeated_race = Task::when_any(&[completion.clone(), completion.clone()]);
    assert!(!joined.is_completed() && !race.is_completed());
    assert!(!joined_ready.is_completed() && !repeated_race.is_completed());
    *terminal.lock() = Some(TerminalHandles {
        completion: completion.clone(),
        shutdown: shutdown.clone(),
        joined: joined.clone(),
        race: race.clone(),
        joined_ready: joined_ready.clone(),
        repeated_race: repeated_race.clone(),
    });
    resume.try_set_result(());
    if result.recv_timeout(Duration::from_secs(2)).is_err() {
        scheduler.shutdown(Duration::from_secs(1));
        panic!("a moved terminal task deadlocked the target");
    }
    wait(completion.observe()).unwrap();
    wait(shutdown.observe()).unwrap();
    wait(joined.observe()).unwrap();
    assert!(wait(race.observe()).unwrap().is_completed_successfully());
    wait(joined_ready.observe()).unwrap();
    assert!(
        wait(repeated_race.observe())
            .unwrap()
            .is_completed_successfully()
    );
    assert_eq!(log.pending_count(), 0);
}
