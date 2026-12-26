//! One process route for the legacy macros. Mods forward to the host without
//! owning a worker; executables admit directly into the existing shared queue.
use std::{
    fmt::{Arguments, Display, Formatter},
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{Mutex, OnceLock},
};

use crate::{
    Level, Sink,
    queued::{LogTarget, QueuedLogger},
};
use yog_script_runtime::TaskError;

const STARTUP_CAPACITY: usize = 256;
const CAPACITY: NonZeroUsize = NonZeroUsize::new(8192).unwrap();
const BATCH_SIZE: NonZeroUsize = NonZeroUsize::new(64).unwrap();

struct Record {
    level: Level,
    message: String,
}

struct SinkTarget(Sink);

impl LogTarget<Record> for SinkTarget {
    async fn write_batch(&mut self, entries: &[Record]) -> Result<(), TaskError> {
        // Calling a synchronous destination is confined to the blocking
        // section of the shared multi-thread runtime, not the producer.
        tokio::task::block_in_place(|| {
            for entry in entries {
                (self.0)(entry.level, &entry.message);
            }
        });
        Ok(())
    }
}

enum Route {
    Forward(Sink),
    Queue(QueuedLogger<Record>),
}

impl Route {
    fn submit(&self, level: Level, args: Arguments<'_>) {
        match self {
            Self::Forward(forward) => forward(level, &args.to_string()),
            Self::Queue(queue) => {
                let _ = queue.try_log_with(|| Record {
                    level,
                    message: args.to_string(),
                });
            }
        }
    }

    fn replay(&self, record: Record) {
        match self {
            Self::Forward(forward) => forward(record.level, &record.message),
            Self::Queue(queue) => {
                let _ = queue.try_log(record);
            }
        }
    }
}

static ROUTE: OnceLock<Route> = OnceLock::new();

struct Startup {
    entries: Vec<Record>,
    installing: bool,
}

static STARTUP: Mutex<Startup> = Mutex::new(Startup {
    entries: Vec::new(),
    installing: false,
});

fn install(route: Route) -> Result<(), ProcessLogError> {
    let mut pending = {
        let mut startup = STARTUP
            .lock()
            .map_err(|_| ProcessLogError::AlreadyInstalled)?;
        if startup.installing || ROUTE.get().is_some() {
            return Err(ProcessLogError::AlreadyInstalled);
        }
        startup.installing = true;
        std::mem::take(&mut startup.entries).into_iter()
    };
    // Reserve the installation, not the mutex, while the host callback
    // runs. Concurrent/reentrant install attempts cannot replace the route;
    // startup producers still discard while this reservation is held.
    while let Some(entry) = pending.next() {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| route.replay(entry))) {
            // A callback may already have observed the failing record, so
            // never retry it. Keep the unattempted FIFO suffix for the next
            // installation and release the mutex before propagating failure.
            {
                let mut startup = STARTUP
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                startup.entries = pending.collect();
                startup.installing = false;
            }
            resume_unwind(payload);
        }
    }
    let mut startup = STARTUP
        .lock()
        .map_err(|_| ProcessLogError::AlreadyInstalled)?;
    let result = ROUTE
        .set(route)
        .map_err(|_| ProcessLogError::AlreadyInstalled);
    startup.installing = false;
    result
}

/// A mod's forwarding function must only submit to its host's asynchronous
/// log route. No worker or scheduler is allocated inside the mod.
pub fn set_forwarder(forward: Sink) {
    let _ = install(Route::Forward(forward));
}

/// Reason the application-wide queue could not be installed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessLogError {
    MissingRuntime,
    AlreadyInstalled,
    InvalidQueue,
}

impl Display for ProcessLogError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::MissingRuntime => "logging requires an entered multi-thread runtime",
            Self::AlreadyInstalled => "process log route already installed",
            Self::InvalidQueue => "invalid process log queue configuration",
        })
    }
}

impl std::error::Error for ProcessLogError {}

/// The application owns the writer's shutdown and drains at its boundary.
pub struct ProcessLog(QueuedLogger<Record>);

impl ProcessLog {
    /// Stop accepting messages and wait for accepted entries.
    pub async fn shutdown(self) -> Result<(), TaskError> {
        self.0.shutdown().observe().await.map(|_| ())
    }
}

/// Install an asynchronous writer on the caller's existing Tokio runtime.
/// # Errors
/// Returns an error before installation if there is no multi-thread runtime,
/// or if the process route has already been installed.
pub fn install_current(sink: Sink) -> Result<ProcessLog, ProcessLogError> {
    let handle =
        tokio::runtime::Handle::try_current().map_err(|_| ProcessLogError::MissingRuntime)?;
    if handle.runtime_flavor() != tokio::runtime::RuntimeFlavor::MultiThread {
        return Err(ProcessLogError::MissingRuntime);
    }
    let queue = QueuedLogger::new_current(SinkTarget(sink), CAPACITY, BATCH_SIZE)
        .map_err(|_| ProcessLogError::InvalidQueue)?;
    install(Route::Queue(queue.clone()))?;
    Ok(ProcessLog(queue))
}

pub(crate) fn submit(level: Level, args: Arguments<'_>) {
    if let Some(route) = ROUTE.get() {
        route.submit(level, args);
        return;
    }
    // Before host registration: bounded, nonblocking admission and no I/O.
    if let Ok(mut startup) = STARTUP.try_lock() {
        if let Some(route) = ROUTE.get() {
            drop(startup);
            route.submit(level, args);
        } else if !startup.installing && startup.entries.len() < STARTUP_CAPACITY {
            // Formatting is caller code and may unwind. The buffer has not
            // changed yet, so release its guard before propagating a panic.
            // Otherwise a single bad startup message poisons installation.
            match catch_unwind(AssertUnwindSafe(|| args.to_string())) {
                Ok(message) => startup.entries.push(Record { level, message }),
                Err(payload) => {
                    drop(startup);
                    resume_unwind(payload);
                }
            }
        }
    }
}
