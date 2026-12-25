//! Tokio schedules independent bounded analysis lanes. Compiler work and
//! blocking stdio never occupy async runtime threads.

use std::{
    io,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use substrate_framing::read_frame;
use tokio::{
    runtime::{Builder, Handle},
    sync::{Notify, Semaphore, mpsc, watch},
    task,
    time::timeout,
};

use super::super::Session;
use super::{Event, Job, Lane, Outcome, Work, dispatch, execute_job};

#[cfg(test)]
mod tests;
mod transport;

// One CPU job per lane prevents project-wide work starving editor requests.
const CPU_LANES: usize = 4;
const MAX_SESSIONS: usize = 8;
const ASYNC_THREADS: usize = 2;
const REQUEST_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = REQUEST_CAPACITY * CPU_LANES;
const DIAGNOSTICS_DEBOUNCE: Duration = Duration::from_millis(75);

/// Each connection owns its generation and close marker. Closing a
/// connection fences outstanding analysis, even before its dispatcher exits.
pub(super) struct SessionLifetime {
    pub(super) generation: Arc<AtomicU64>,
    closed: AtomicBool,
    close_notify: Notify,
}

impl SessionLifetime {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            generation: Arc::new(AtomicU64::new(0)),
            closed: AtomicBool::new(false),
            close_notify: Notify::new(),
        })
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub(super) fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            self.generation.fetch_add(1, Ordering::AcqRel);
            self.close_notify.notify_waiters();
        }
    }

    async fn wait_closed(&self) {
        let notified = self.close_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !self.is_closed() {
            notified.await;
        }
    }
}

pub(super) struct DiagnosticSnapshot {
    snapshot: Mutex<Session>,
    pub(super) epoch: u64,
    pub(super) last_closed_epoch: u64,
}

impl DiagnosticSnapshot {
    pub(super) fn new(snapshot: Session, epoch: u64, last_closed_epoch: u64) -> Self {
        Self {
            snapshot: Mutex::new(snapshot),
            epoch,
            last_closed_epoch,
        }
    }

    fn job(&self, completed_epoch: u64) -> Job {
        // The session has local hierarchy handles (not Sync). Only clone the
        // immutable document snapshot here; no guard crosses an await.
        let snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .snapshot();
        Job {
            snapshot,
            epoch: self.epoch,
            work: Work::Diagnostics {
                closed: self.last_closed_epoch > completed_epoch,
            },
        }
    }
}

pub(super) struct Workers {
    pub(super) interactive: mpsc::Sender<Job>,
    pub(super) decorations: mpsc::Sender<Job>,
    pub(super) references: mpsc::Sender<Job>,
    pub(super) diagnostics: watch::Sender<Option<Arc<DiagnosticSnapshot>>>,
}

impl Workers {
    fn spawn(
        runtime: &Handle,
        events: &mpsc::Sender<Event>,
        lifetime: &Arc<SessionLifetime>,
        cpu: &Arc<Semaphore>,
    ) -> Self {
        let start = || {
            let (send, receive) = mpsc::channel(REQUEST_CAPACITY);
            runtime.spawn(worker(
                receive,
                events.clone(),
                Arc::clone(lifetime),
                Arc::clone(cpu),
            ));
            send
        };
        let (diagnostics, receiver) = watch::channel(None);
        runtime.spawn(diagnostics_worker(
            receiver,
            events.clone(),
            Arc::clone(lifetime),
            Arc::clone(cpu),
        ));
        Self {
            interactive: start(),
            decorations: start(),
            references: start(),
            diagnostics,
        }
    }

    pub(super) fn lane(&self, lane: Lane) -> &mpsc::Sender<Job> {
        match lane {
            Lane::Interactive => &self.interactive,
            Lane::Decorations => &self.decorations,
            Lane::References => &self.references,
        }
    }
}

fn runtime(blocking_threads: usize) -> io::Result<tokio::runtime::Runtime> {
    Builder::new_multi_thread()
        .worker_threads(ASYNC_THREADS)
        .max_blocking_threads(blocking_threads)
        .enable_all()
        .build()
}

fn install_logging() -> io::Result<yog_logging::ProcessLog> {
    yog_logging::install_current(|level, message| eprintln!("{level:?}: {message}"))
        .map_err(io::Error::other)
}

pub(super) fn run() -> io::Result<()> {
    let runtime = runtime(CPU_LANES)?;
    let logging = runtime.block_on(async { install_logging() })?;
    let (events, input) = mpsc::channel(EVENT_CAPACITY);
    let lifetime = SessionLifetime::new();
    let cpu = Arc::new(Semaphore::new(CPU_LANES));
    let workers = Workers::spawn(runtime.handle(), &events, &lifetime, &cpu);
    thread::spawn(move || read_input(events));
    // The calling thread owns the protocol state, not an async worker.
    let result = dispatch(input, workers, Arc::clone(&lifetime), io::stdout().lock());
    lifetime.close();
    let drained = runtime
        .block_on(logging.shutdown())
        .map_err(io::Error::other);
    runtime.shutdown_background();
    result.and(drained)
}

pub(super) fn listen(endpoint: &str, health: Option<&str>) -> io::Result<()> {
    let runtime = runtime(CPU_LANES + MAX_SESSIONS)?;
    let result = runtime.block_on(async {
        let logging = install_logging()?;
        let result = transport::listen(endpoint, health).await;
        result.and(logging.shutdown().await.map_err(io::Error::other))
    });
    runtime.shutdown_background();
    result
}

fn read_input(events: mpsc::Sender<Event>) {
    let mut input = io::stdin().lock();
    loop {
        let event = match read_frame(&mut input) {
            Ok(Some(frame)) => Event::Frame(frame),
            Ok(None) => {
                let _ = events.blocking_send(Event::End);
                return;
            }
            Err(error) => {
                let _ = events.blocking_send(Event::ReadError(error));
                return;
            }
        };
        if events.blocking_send(event).is_err() {
            return;
        }
    }
}

/// A panic in a single CPU job must not terminate its lane or the server.
async fn compute(job: Job, lifetime: Arc<SessionLifetime>, cpu: Arc<Semaphore>) -> Option<Outcome> {
    if lifetime.is_closed() {
        return None;
    }
    let generation = &lifetime.generation;
    // Obsolete jobs only produce a fenced response, never wait for CPU capacity.
    if generation.load(Ordering::Acquire) != job.epoch
        || matches!(&job.work, Work::Request {cancelled, ..} if cancelled.load(Ordering::Acquire))
    {
        return execute_job(job, generation);
    }
    let permit = tokio::select! {
        biased;
        _ = lifetime.wait_closed() => return None,
        permit = cpu.acquire_owned() => permit.ok()?,
    };
    if lifetime.is_closed() {
        return None;
    }
    let failed = match &job.work {
        Work::Request { id, cancelled, .. } => Some(Outcome::Request {
            id: id.clone(),
            epoch: job.epoch,
            cancelled: Arc::clone(cancelled),
            result: Err((-32603, "Analyzer request failed".into())),
        }),
        Work::Diagnostics { .. } => None,
    };
    match task::spawn_blocking(move || {
        // Keep the CPU permit until computation itself ends, even if its
        // supervising async task is cancelled on disconnect.
        let _permit = permit;
        if lifetime.is_closed() {
            return None;
        }
        execute_job(job, &lifetime.generation)
    })
    .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            yog_logging::error!("Analyzer CPU job failed: {error}");
            failed
        }
    }
}

pub(super) async fn worker(
    mut jobs: mpsc::Receiver<Job>,
    events: mpsc::Sender<Event>,
    lifetime: Arc<SessionLifetime>,
    cpu: Arc<Semaphore>,
) {
    loop {
        let job = tokio::select! {
            biased;
            _ = lifetime.wait_closed() => return,
            job = jobs.recv() => job,
        };
        let Some(job) = job else {
            return;
        };
        if let Some(outcome) = compute(job, Arc::clone(&lifetime), Arc::clone(&cpu)).await {
            tokio::select! {
                biased;
                _ = lifetime.wait_closed() => return,
                result = events.send(Event::Done(outcome)) => if result.is_err() { return; },
            }
        }
    }
}

async fn diagnostics_worker(
    mut changes: watch::Receiver<Option<Arc<DiagnosticSnapshot>>>,
    events: mpsc::Sender<Event>,
    lifetime: Arc<SessionLifetime>,
    cpu: Arc<Semaphore>,
) {
    let mut completed_epoch = 0;
    loop {
        tokio::select! {
            biased;
            _ = lifetime.wait_closed() => return,
            changed = changes.changed() => if changed.is_err() { return; },
        }
        // The watch channel has one slot; new edits replace obsolete snapshots.
        loop {
            tokio::select! {
                biased;
                _ = lifetime.wait_closed() => return,
                changed = timeout(DIAGNOSTICS_DEBOUNCE, changes.changed()) => match changed {
                    Ok(Ok(())) => continue,
                    Ok(Err(_)) => return,
                    Err(_) => break,
                }
            }
        }
        let current = changes.borrow_and_update().clone();
        let Some(current) = current else {
            continue;
        };
        let job = current.job(completed_epoch);
        if let Some(outcome) = compute(job, Arc::clone(&lifetime), Arc::clone(&cpu)).await {
            tokio::select! {
                biased;
                _ = lifetime.wait_closed() => return,
                result = events.send(Event::Done(outcome)) => if result.is_err() { return; },
            }
            completed_epoch = current.epoch;
        }
    }
}
