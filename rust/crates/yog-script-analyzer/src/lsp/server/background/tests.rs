use super::*;
#[test]
fn lanes_keep_interactive_and_visible_requests_out_of_reference_and_diagnostics_queues() {
    let (interactive, interactive_jobs) = mpsc::channel();
    let (decorations, decoration_jobs) = mpsc::channel();
    let (references, reference_jobs) = mpsc::channel();
    let (diagnostics, diagnostic_jobs) = mpsc::channel();
    let mut dispatcher = Dispatcher {
        generation: Arc::new(AtomicU64::new(0)),
        workers: Workers {
            interactive,
            decorations,
            references,
            diagnostics,
        },
        pending: HashMap::new(),
    };
    let mut session = Session {
        initialized: true,
        completion_snippets: true,
        signature_label_offsets: true,
        completion_label_details: true,
        versioned_edits: true,
        resource_create: true,
        ..Session::default()
    };
    let mut output = Vec::new();
    dispatcher
        .enqueue(
            &dispatcher.workers.diagnostics,
            session.snapshot(),
            Work::Diagnostics { closed: false },
        )
        .unwrap();
    for (index, method) in [
        "textDocument/codeLens",
        "textDocument/semanticTokens/full",
        "textDocument/completion",
    ]
    .iter()
    .enumerate()
    {
        dispatcher
            .request(&mut session, &mut output, json!(index), method, Value::Null)
            .unwrap();
    }
    assert!(
        output.is_empty(),
        "interactive computation must not run on the dispatcher"
    );
    assert!(matches!(
        diagnostic_jobs.try_recv().unwrap().work,
        Work::Diagnostics { .. }
    ));
    assert!(
        matches!(reference_jobs.try_recv().unwrap().work, Work::Request{id, ..} if id == json!(0))
    );
    assert!(
        matches!(decoration_jobs.try_recv().unwrap().work, Work::Request{id, ..} if id == json!(1))
    );
    let interactive = interactive_jobs.try_recv().unwrap();
    assert!(matches!(interactive.work, Work::Request{id, ..} if id == json!(2)));
    assert!(interactive.snapshot.completion_snippets);
    assert!(interactive.snapshot.signature_label_offsets);
    assert!(interactive.snapshot.completion_label_details);
    assert!(interactive.snapshot.versioned_edits);
    assert!(interactive.snapshot.resource_create);
}

#[test]
fn diagnostics_burst_keeps_latest_snapshot_and_close_marker() {
    let (send, receive) = mpsc::channel();
    for epoch in 2..6 {
        send.send(Job {
            snapshot: Session::default(),
            epoch,
            work: Work::Diagnostics { closed: epoch == 3 },
        })
        .unwrap();
    }
    drop(send);
    let latest = latest_diagnostics(
        Job {
            snapshot: Session::default(),
            epoch: 1,
            work: Work::Diagnostics { closed: false },
        },
        &receive,
    );
    assert_eq!(latest.epoch, 5);
    assert!(matches!(latest.work, Work::Diagnostics { closed: true }));
}

#[test]
fn obsolete_and_cancelled_background_jobs_do_not_run() {
    let (send_jobs, jobs) = mpsc::channel();
    let (events, outcomes) = mpsc::channel();
    let generation = Arc::new(AtomicU64::new(2));
    let epoch = Arc::clone(&generation);
    let thread = thread::spawn(move || worker(jobs, events, epoch));
    for (id, epoch, flag) in [(1, 1, false), (2, 2, true)] {
        send_jobs
            .send(Job {
                snapshot: Session::default(),
                epoch,
                work: Work::Request {
                    id: json!(id),
                    method: "textDocument/codeLens".into(),
                    params: Value::Null,
                    cancelled: Arc::new(AtomicBool::new(flag)),
                },
            })
            .unwrap();
    }
    drop(send_jobs);
    for expected in [-32801, -32800] {
        match outcomes.recv().unwrap() {
            Event::Done(Outcome::Request {
                result: Err((code, _)),
                ..
            }) => assert_eq!(code, expected),
            _ => panic!("expected a fenced error"),
        }
    }
    thread.join().unwrap();
}
