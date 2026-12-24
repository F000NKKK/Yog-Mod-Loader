//! Foreground requests must not wait behind project-wide diagnostics or
//! CodeLens. Separate workers consume immutable versioned buffer snapshots;
//! only the main event loop writes JSON-RPC responses.

use lsp_types::PublishDiagnosticsParams;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};
use substrate_framing::{read_frame, write_frame};

use super::Session;

type Response = Result<Value, (i32, String)>;

enum Event {
    Frame(Value),
    End,
    ReadError(io::Error),
    Done(Outcome),
}
enum Work {
    Request {
        id: Value,
        method: String,
        params: Value,
        cancelled: Arc<AtomicBool>,
    },
    Diagnostics {
        closed: bool,
    },
}
struct Job {
    snapshot: Session,
    epoch: u64,
    work: Work,
}
enum Outcome {
    Request {
        id: Value,
        epoch: u64,
        cancelled: Arc<AtomicBool>,
        result: Response,
    },
    Diagnostics {
        epoch: u64,
        params: Vec<PublishDiagnosticsParams>,
        closed: bool,
    },
}

pub(super) struct Cancellation {
    generation: Arc<AtomicU64>,
    epoch: u64,
    flag: Arc<AtomicBool>,
}
impl Cancellation {
    pub(super) fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Acquire) || self.generation.load(Ordering::Acquire) != self.epoch
    }
}

#[derive(Clone, Copy)]
enum Lane {
    Interactive,
    Decorations,
    References,
}

impl Lane {
    fn for_request(method: &str) -> Option<Self> {
        match method {
            "textDocument/codeLens" | "textDocument/references" | "workspace/symbol" => {
                Some(Self::References)
            }
            "textDocument/semanticTokens/full"
            | "textDocument/inlayHint"
            | "textDocument/documentHighlight"
            | "textDocument/foldingRange"
            | "textDocument/documentSymbol"
            | "workspace/semanticTokensPreview" => Some(Self::Decorations),
            "textDocument/completion"
            | "textDocument/hover"
            | "textDocument/signatureHelp"
            | "textDocument/definition"
            | "textDocument/typeDefinition"
            | "textDocument/implementation"
            | "textDocument/formatting"
            | "textDocument/rangeFormatting"
            | "textDocument/onTypeFormatting"
            | "textDocument/codeAction"
            | "textDocument/prepareRename"
            | "textDocument/rename" => Some(Self::Interactive),
            // Hierarchy handles and lifecycle belong to the owning session.
            _ => None,
        }
    }
}

struct Workers {
    interactive: Sender<Job>,
    decorations: Sender<Job>,
    references: Sender<Job>,
    diagnostics: Sender<Job>,
}

impl Workers {
    fn spawn(events: &Sender<Event>, generation: &Arc<AtomicU64>) -> Self {
        let start = || {
            let (send, receive) = mpsc::channel();
            let events = events.clone();
            let generation = Arc::clone(generation);
            thread::spawn(move || worker(receive, events, generation));
            send
        };
        Self {
            interactive: start(),
            decorations: start(),
            references: start(),
            diagnostics: start(),
        }
    }

    fn lane(&self, lane: Lane) -> &Sender<Job> {
        match lane {
            Lane::Interactive => &self.interactive,
            Lane::Decorations => &self.decorations,
            Lane::References => &self.references,
        }
    }
}

fn read_input(events: Sender<Event>) {
    let mut input = io::stdin().lock();
    loop {
        let event = match read_frame(&mut input) {
            Ok(Some(frame)) => Event::Frame(frame),
            Ok(None) => {
                let _ = events.send(Event::End);
                return;
            }
            Err(error) => {
                let _ = events.send(Event::ReadError(error));
                return;
            }
        };
        if events.send(event).is_err() {
            return;
        }
    }
}

fn cancelled() -> (i32, String) {
    (-32800, "Request cancelled".into())
}
fn modified() -> (i32, String) {
    (-32801, "Content modified".into())
}

const DIAGNOSTICS_DEBOUNCE: Duration = Duration::from_millis(75);

/// The diagnostics lane receives only diagnostic jobs. Check the newest
/// snapshot after a typing burst, rather than rechecking every intermediate
/// buffer. Retain the close marker for workspace refresh accounting.
fn latest_diagnostics(mut job: Job, jobs: &Receiver<Job>) -> Job {
    let mut any_closed = matches!(job.work, Work::Diagnostics { closed: true });
    while let Ok(next) = jobs.recv_timeout(DIAGNOSTICS_DEBOUNCE) {
        any_closed |= matches!(next.work, Work::Diagnostics { closed: true });
        job = next;
    }
    job.work = Work::Diagnostics { closed: any_closed };
    job
}

fn worker(jobs: Receiver<Job>, events: Sender<Event>, generation: Arc<AtomicU64>) {
    while let Ok(job) = jobs.recv() {
        let Job {
            mut snapshot,
            epoch,
            work,
        } = if matches!(job.work, Work::Diagnostics { .. }) {
            latest_diagnostics(job, &jobs)
        } else {
            job
        };
        let stale = || generation.load(Ordering::Acquire) != epoch;
        let outcome = match work {
            Work::Request {
                id,
                method,
                params,
                cancelled: flag,
            } => {
                let result = if flag.load(Ordering::Acquire) {
                    Err(cancelled())
                } else if stale() {
                    Err(modified())
                } else {
                    snapshot.background_cancel = Some(Cancellation {
                        generation: Arc::clone(&generation),
                        epoch,
                        flag: Arc::clone(&flag),
                    });
                    snapshot.request(&method, params)
                };
                Outcome::Request {
                    id,
                    epoch,
                    cancelled: flag,
                    result,
                }
            }
            Work::Diagnostics { closed } => {
                if stale() {
                    continue;
                }
                let params = snapshot.diagnostics_for(stale);
                if stale() {
                    continue;
                }
                Outcome::Diagnostics {
                    epoch,
                    params,
                    closed,
                }
            }
        };
        if events.send(Event::Done(outcome)).is_err() {
            return;
        }
    }
}

fn response(output: &mut impl io::Write, id: &Value, result: Response) -> io::Result<()> {
    let value = match result {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err((code, message)) => {
            json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
        }
    };
    write_frame(output, &value)
}

fn publish(output: &mut impl io::Write, params: PublishDiagnosticsParams) -> io::Result<()> {
    write_frame(
        output,
        &json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":params}),
    )
}

struct Dispatcher {
    generation: Arc<AtomicU64>,
    workers: Workers,
    pending: HashMap<String, Arc<AtomicBool>>,
}

impl Dispatcher {
    fn epoch(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    fn enqueue(&self, jobs: &Sender<Job>, snapshot: Session, work: Work) -> io::Result<()> {
        jobs.send(Job {
            snapshot,
            epoch: self.epoch(),
            work,
        })
        .map_err(|_| io::Error::other("LSP background worker exited"))
    }
    fn request(
        &mut self,
        session: &mut Session,
        output: &mut impl io::Write,
        id: Value,
        method: &str,
        params: Value,
    ) -> io::Result<()> {
        if session.initialized
            && !session.shutdown
            && let Some(lane) = Lane::for_request(method)
        {
            let flag = Arc::new(AtomicBool::new(false));
            self.pending.insert(id.to_string(), Arc::clone(&flag));
            self.enqueue(
                self.workers.lane(lane),
                session.snapshot(),
                Work::Request {
                    id,
                    method: method.to_owned(),
                    params,
                    cancelled: flag,
                },
            )
        } else {
            response(output, &id, session.request(method, params))
        }
    }
    fn notify(
        &mut self,
        session: &mut Session,
        output: &mut impl io::Write,
        method: &str,
        params: Value,
    ) -> io::Result<()> {
        if method == "$/cancelRequest" {
            if let Some(id) = params
                .get("id")
                .and_then(|id| self.pending.get(&id.to_string()))
            {
                id.store(true, Ordering::Release);
            }
        } else if let Some((uri, closed)) = session.notify(method, params) {
            self.generation.fetch_add(1, Ordering::AcqRel);
            if closed {
                publish(output, PublishDiagnosticsParams::new(uri, vec![], None))?;
            }
            self.enqueue(
                &self.workers.diagnostics,
                session.snapshot(),
                Work::Diagnostics { closed },
            )?;
        }
        Ok(())
    }
    fn finish(
        &mut self,
        session: &mut Session,
        output: &mut impl io::Write,
        outcome: Outcome,
    ) -> io::Result<()> {
        match outcome {
            Outcome::Request {
                id,
                epoch,
                cancelled: flag,
                result,
            } => {
                self.pending.remove(&id.to_string());
                let result = if flag.load(Ordering::Acquire) {
                    Err(cancelled())
                } else if epoch != self.epoch() {
                    Err(modified())
                } else {
                    result
                };
                response(output, &id, result)?;
            }
            Outcome::Diagnostics {
                epoch,
                params,
                closed,
            } if epoch == self.epoch() && !session.shutdown => {
                let affected = params.len() + usize::from(closed);
                for params in params {
                    publish(output, params)?;
                }
                for refresh in session.refresh_requests(affected) {
                    write_frame(output, &refresh)?;
                }
            }
            Outcome::Diagnostics { .. } => {}
        }
        Ok(())
    }
}

pub(super) fn run() -> io::Result<()> {
    let (events, input) = mpsc::channel();
    let generation = Arc::new(AtomicU64::new(0));
    let workers = Workers::spawn(&events, &generation);
    thread::spawn(move || read_input(events));
    let mut dispatcher = Dispatcher {
        generation,
        workers,
        pending: HashMap::new(),
    };
    let mut session = Session::default();
    let mut output = io::stdout().lock();
    while let Ok(event) = input.recv() {
        match event {
            Event::Frame(mut message) => {
                let params = message["params"].take();
                let Some(method) = message["method"].as_str() else {
                    continue;
                };
                if let Some(id) = message.get("id") {
                    dispatcher.request(&mut session, &mut output, id.clone(), method, params)?;
                } else if method == "exit" {
                    return if session.shutdown {
                        Ok(())
                    } else {
                        Err(io::Error::other("LSP exit before shutdown"))
                    };
                } else {
                    dispatcher.notify(&mut session, &mut output, method, params)?;
                }
            }
            Event::Done(outcome) => dispatcher.finish(&mut session, &mut output, outcome)?,
            Event::ReadError(error) => return Err(error),
            Event::End => return Ok(()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
