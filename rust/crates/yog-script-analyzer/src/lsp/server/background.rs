//! Foreground requests must not wait behind project-wide diagnostics or
//! CodeLens. Separate workers consume immutable versioned buffer snapshots;
//! only the main event loop writes JSON-RPC responses.

mod runtime;

use lsp_types::PublishDiagnosticsParams;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use substrate_framing::write_frame;
use tokio::sync::mpsc;

use super::Session;
use runtime::{DiagnosticSnapshot, SessionLifetime, Workers};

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

fn cancelled() -> (i32, String) {
    (-32800, "Request cancelled".into())
}
fn modified() -> (i32, String) {
    (-32801, "Content modified".into())
}

fn execute_job(
    Job {
        mut snapshot,
        epoch,
        work,
    }: Job,
    generation: &Arc<AtomicU64>,
) -> Option<Outcome> {
    let stale = || generation.load(Ordering::Acquire) != epoch;
    match work {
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
                    generation: Arc::clone(generation),
                    epoch,
                    flag: Arc::clone(&flag),
                });
                snapshot.request(&method, params)
            };
            Some(Outcome::Request {
                id,
                epoch,
                cancelled: flag,
                result,
            })
        }
        Work::Diagnostics { closed } => {
            if stale() {
                return None;
            }
            let params = snapshot.diagnostics_for(stale);
            (!stale()).then_some(Outcome::Diagnostics {
                epoch,
                params,
                closed,
            })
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
    last_closed_epoch: u64,
}

impl Dispatcher {
    fn epoch(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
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
            let job = Job {
                snapshot: session.snapshot(),
                epoch: self.epoch(),
                work: Work::Request {
                    id: id.clone(),
                    method: method.to_owned(),
                    params,
                    cancelled: Arc::clone(&flag),
                },
            };
            match self.workers.lane(lane).try_send(job) {
                Ok(()) => {
                    self.pending.insert(id.to_string(), flag);
                    Ok(())
                }
                Err(mpsc::error::TrySendError::Full(_)) => response(
                    output,
                    &id,
                    Err((
                        -32803,
                        "Analyzer request queue is busy; retry the request".into(),
                    )),
                ),
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    response(output, &id, Err((-32603, "Analyzer worker stopped".into())))
                }
            }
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
            let epoch = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
            if closed {
                self.last_closed_epoch = epoch;
                publish(output, PublishDiagnosticsParams::new(uri, vec![], None))?;
            }
            self.workers
                .diagnostics
                .send_replace(Some(Arc::new(DiagnosticSnapshot::new(
                    session.snapshot(),
                    epoch,
                    self.last_closed_epoch,
                ))));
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

impl Drop for Dispatcher {
    fn drop(&mut self) {
        for flag in self.pending.values() {
            flag.store(true, Ordering::Release);
        }
    }
}

pub(super) fn run() -> io::Result<()> {
    runtime::run()
}

pub(super) fn listen(endpoint: &str, health: Option<&str>) -> io::Result<()> {
    runtime::listen(endpoint, health)
}

fn dispatch(
    mut input: mpsc::Receiver<Event>,
    workers: Workers,
    lifetime: Arc<SessionLifetime>,
    mut output: impl io::Write,
) -> io::Result<()> {
    let mut dispatcher = Dispatcher {
        generation: Arc::clone(&lifetime.generation),
        workers,
        pending: HashMap::new(),
        last_closed_epoch: 0,
    };
    let mut session = Session::default();
    while let Some(event) = input.blocking_recv() {
        if lifetime.is_closed() {
            return Ok(());
        }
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
