//! Tokio schedules independent bounded analysis lanes. Compiler work and
//! blocking stdio never occupy async runtime threads.

use std::{
    io,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use substrate_framing::read_frame;
use tokio::{
    runtime::{Builder, Handle},
    sync::{mpsc, watch},
    task,
    time::timeout,
};

use super::super::Session;
use super::{Event, Job, Lane, Outcome, Work, execute_job};

// One CPU job per lane prevents project-wide work starving editor requests.
const CPU_LANES: usize = 4;
const ASYNC_THREADS: usize = 2;
const REQUEST_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = REQUEST_CAPACITY * CPU_LANES;
const DIAGNOSTICS_DEBOUNCE: Duration = Duration::from_millis(75);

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
    fn spawn(runtime: &Handle, events: &mpsc::Sender<Event>, generation: &Arc<AtomicU64>) -> Self {
        let start = || {
            let (send, receive) = mpsc::channel(REQUEST_CAPACITY);
            runtime.spawn(worker(receive, events.clone(), Arc::clone(generation)));
            send
        };
        let (diagnostics, receiver) = watch::channel(None);
        runtime.spawn(diagnostics_worker(
            receiver,
            events.clone(),
            Arc::clone(generation),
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

pub(super) fn run(
    dispatch: impl FnOnce(mpsc::Receiver<Event>, Workers, Arc<AtomicU64>) -> io::Result<()>,
) -> io::Result<()> {
    let runtime = Builder::new_multi_thread()
        .worker_threads(ASYNC_THREADS)
        .max_blocking_threads(CPU_LANES)
        .enable_time()
        .build()?;
    let (events, input) = mpsc::channel(EVENT_CAPACITY);
    let generation = Arc::new(AtomicU64::new(0));
    let workers = Workers::spawn(runtime.handle(), &events, &generation);
    thread::spawn(move || read_input(events));
    // The calling thread owns the protocol state, not an async worker.
    let result = dispatch(input, workers, Arc::clone(&generation));
    generation.fetch_add(1, Ordering::AcqRel);
    // Stdio exit must not wait for an obsolete CPU-heavy request.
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
async fn compute(job: Job, generation: Arc<AtomicU64>) -> Option<Outcome> {
    let failed = match &job.work {
        Work::Request { id, cancelled, .. } => Some(Outcome::Request {
            id: id.clone(),
            epoch: job.epoch,
            cancelled: Arc::clone(cancelled),
            result: Err((-32603, "Analyzer request failed".into())),
        }),
        Work::Diagnostics { .. } => None,
    };
    match task::spawn_blocking(move || execute_job(job, &generation)).await {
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
    generation: Arc<AtomicU64>,
) {
    while let Some(job) = jobs.recv().await {
        if let Some(outcome) = compute(job, Arc::clone(&generation)).await
            && events.send(Event::Done(outcome)).await.is_err()
        {
            return;
        }
    }
}

async fn diagnostics_worker(
    mut changes: watch::Receiver<Option<Arc<DiagnosticSnapshot>>>,
    events: mpsc::Sender<Event>,
    generation: Arc<AtomicU64>,
) {
    let mut completed_epoch = 0;
    while changes.changed().await.is_ok() {
        // The watch channel has one slot; new edits replace obsolete snapshots.
        loop {
            match timeout(DIAGNOSTICS_DEBOUNCE, changes.changed()).await {
                Ok(Ok(())) => continue,
                Ok(Err(_)) => return,
                Err(_) => break,
            }
        }
        let current = changes.borrow_and_update().clone();
        let Some(current) = current else {
            continue;
        };
        let job = current.job(completed_epoch);
        if let Some(outcome) = compute(job, Arc::clone(&generation)).await {
            if events.send(Event::Done(outcome)).await.is_err() {
                return;
            }
            completed_epoch = current.epoch;
        }
    }
}
