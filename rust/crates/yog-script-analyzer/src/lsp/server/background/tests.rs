use super::*;
#[test]
fn lanes_keep_interactive_and_visible_requests_out_of_reference_and_diagnostics_queues() {
    let (interactive, mut interactive_jobs) = mpsc::channel(2);
    let (decorations, mut decoration_jobs) = mpsc::channel(2);
    let (references, mut reference_jobs) = mpsc::channel(2);
    let (diagnostics, diagnostic_jobs) = tokio::sync::watch::channel(None);
    let mut dispatcher = Dispatcher {
        generation: Arc::new(AtomicU64::new(0)),
        workers: Workers {
            interactive,
            decorations,
            references,
            diagnostics,
        },
        pending: HashMap::new(),
        last_closed_epoch: 0,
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
        .workers
        .diagnostics
        .send_replace(Some(Arc::new(DiagnosticSnapshot::new(
            session.snapshot(),
            0,
            0,
        ))));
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
    assert_eq!(diagnostic_jobs.borrow().as_ref().unwrap().epoch, 0);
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
    let (send, receive) = tokio::sync::watch::channel(None);
    for epoch in 1..6 {
        send.send_replace(Some(Arc::new(DiagnosticSnapshot::new(
            Session::default(),
            epoch,
            if epoch >= 3 { 3 } else { 0 },
        ))));
    }
    let latest = receive.borrow();
    let latest = latest.as_ref().unwrap();
    assert_eq!(latest.epoch, 5);
    assert_eq!(latest.last_closed_epoch, 3);
}

#[test]
fn obsolete_and_cancelled_background_jobs_do_not_run() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .build()
        .unwrap();
    let (send_jobs, jobs) = mpsc::channel(2);
    let (events, mut outcomes) = mpsc::channel(2);
    let lifetime = runtime::SessionLifetime::new();
    lifetime.generation.store(2, Ordering::Release);
    let cpu = Arc::new(tokio::sync::Semaphore::new(1));
    let handle = runtime.spawn(runtime::worker(jobs, events, lifetime, cpu));
    for (id, epoch, flag) in [(1, 1, false), (2, 2, true)] {
        send_jobs
            .blocking_send(Job {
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
        match outcomes.blocking_recv().unwrap() {
            Event::Done(Outcome::Request {
                result: Err((code, _)),
                ..
            }) => assert_eq!(code, expected),
            _ => panic!("expected a fenced error"),
        }
    }
    runtime.block_on(handle).unwrap();
}

#[test]
fn overflowing_one_lane_does_not_block_another() {
    let (interactive, _interactive_jobs) = mpsc::channel(1);
    let (decorations, mut decoration_jobs) = mpsc::channel(1);
    let (references, _reference_jobs) = mpsc::channel(1);
    let (diagnostics, _diagnostics) = tokio::sync::watch::channel(None);
    let mut dispatcher = Dispatcher {
        generation: Arc::new(AtomicU64::new(0)),
        workers: Workers {
            interactive,
            decorations,
            references,
            diagnostics,
        },
        pending: HashMap::new(),
        last_closed_epoch: 0,
    };
    let mut session = Session {
        initialized: true,
        ..Session::default()
    };
    let mut output = Vec::new();
    for (id, method) in [
        (1, "textDocument/completion"),
        (2, "textDocument/completion"),
        (3, "textDocument/semanticTokens/full"),
    ] {
        dispatcher
            .request(&mut session, &mut output, json!(id), method, Value::Null)
            .unwrap();
    }
    let response = substrate_framing::read_frame(&mut std::io::Cursor::new(output))
        .unwrap()
        .unwrap();
    assert_eq!(response["id"], 2);
    assert_eq!(response["error"]["code"], -32803);
    assert!(
        matches!(decoration_jobs.try_recv().unwrap().work, Work::Request {id, ..} if id == json!(3))
    );
    assert_eq!(dispatcher.pending.len(), 2);
}
