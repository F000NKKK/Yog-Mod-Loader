//! One process route for the legacy macros. Mods forward to the host without
//! owning a worker; executables admit directly into the existing shared queue.
use std::{
    fmt::{Arguments, Display, Formatter},
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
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

// Preserve one producer's startup admission order without holding the
// buffer gate across caller formatting. Startup contenders still discard.
static STARTUP_FORMATTING: AtomicBool = AtomicBool::new(false);

struct StartupFormatting;

impl StartupFormatting {
    fn reserve() -> Option<Self> {
        STARTUP_FORMATTING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for StartupFormatting {
    fn drop(&mut self) {
        STARTUP_FORMATTING.store(false, Ordering::Release);
    }
}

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
    loop {
        while let Some(entry) = pending.next() {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| route.replay(entry))) {
                // A callback may already have observed the failing record, so
                // never retry it. Keep the unattempted FIFO suffix, followed
                // by any producer admitted before installation began.
                {
                    let mut startup = STARTUP
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let mut suffix = pending.collect::<Vec<_>>();
                    suffix.append(&mut startup.entries);
                    startup.entries = suffix;
                    startup.installing = false;
                }
                resume_unwind(payload);
            }
        }
        let mut startup = STARTUP
            .lock()
            .map_err(|_| ProcessLogError::AlreadyInstalled)?;
        if startup.entries.is_empty() {
            let result = ROUTE
                .set(route)
                .map_err(|_| ProcessLogError::AlreadyInstalled);
            startup.installing = false;
            return result;
        }
        // Only a formatter which reserved before installation could publish
        // here. Replay it in FIFO order before making the route visible.
        pending = std::mem::take(&mut startup.entries).into_iter();
    }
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
    if let Ok(startup) = STARTUP.try_lock() {
        if let Some(route) = ROUTE.get() {
            drop(startup);
            route.submit(level, args);
        } else if !startup.installing
            && startup.entries.len() < STARTUP_CAPACITY
            && let Some(_reservation) = StartupFormatting::reserve()
        {
            drop(startup);
            // Display is caller code and may reenter installation or panic.
            // Neither the buffer mutex nor the install reservation is held.
            publish_startup(Record {
                level,
                message: args.to_string(),
            });
        }
    }
}

fn publish_startup(record: Record) {
    // Installation may have raced the formatter. A completed route accepts
    // the already formatted record once; a still-replaying route collects
    // this pre-admitted record without waiting on the replay callback.
    if let Some(route) = ROUTE.get() {
        route.replay(record);
    } else if let Ok(mut startup) = STARTUP.try_lock() {
        if let Some(route) = ROUTE.get() {
            drop(startup);
            route.replay(record);
        } else {
            debug_assert!(startup.entries.len() < STARTUP_CAPACITY);
            startup.entries.push(record);
        }
    } else if let Some(route) = ROUTE.get() {
        route.replay(record);
    }
}
