use super::*;
use std::borrow::Cow;
use yog_logging::queued::{
    FilteredWrite, LogField, LogLayout, LogLevel, LogValue, LoggerFilterOptions,
    StructuredLogEvent, StructuredLogPayload,
};

fn field(name: &'static str, value: LogValue) -> LogField {
    LogField {
        name: Cow::Borrowed(name),
        value,
    }
}

fn payload(id: i32) -> StructuredLogPayload {
    StructuredLogPayload {
        event_id: EventId {
            id,
            name: Some("Tick".into()),
        },
        message: "Processed packet".into(),
        error: Some("retry".into()),
        template: Some("Processed {Count}".into()),
        fields: vec![
            field("Count", LogValue::I32(id)),
            field("Unsigned", LogValue::U64(u64::MAX)),
            field("Signed", LogValue::I64(i64::MIN)),
            field("NegativeZero", LogValue::F64(-0.0)),
            field("Float", LogValue::F32(1.25)),
            field("Alive", LogValue::Bool(true)),
            field("Text", LogValue::Text("Йог".into())),
            field("Empty", LogValue::Null),
            field("Count", LogValue::I32(id + 1)),
        ],
    }
}

fn event_with_fields(id: i32) -> StructuredLogEvent {
    let payload = payload(id);
    StructuredLogEvent {
        level: LogLevel::Debug,
        category: Arc::from("Game.Render"),
        event_id: payload.event_id,
        message: payload.message,
        error: payload.error,
        template: payload.template,
        fields: payload.fields,
    }
}

#[test]
fn compiled_layout_preserves_types_order_literals_and_missing_fields() {
    let event = event_with_fields(7);
    let layout = LogLayout::compile(
        "$$${level} ${logger} #${event-id}:${event-name} ${message} [${exception}] ${message-template} ${event-properties:item=Count}/${event-properties:item=Unsigned}/${event-properties:item=Signed}/${event-properties:item=NegativeZero}/${event-properties:item=Float}/${event-properties:item=Alive}/${event-properties:item=Text}/${event-properties:item=Empty}/${event-properties:item=Missing} $x $",
    ).unwrap();
    let expected = "$Debug Game.Render #7:Tick Processed packet [retry] Processed {Count} 8/18446744073709551615/-9223372036854775808/-0/1.25/true/Йог/null/ $x $";
    assert_eq!(layout.render(&event), expected);
    let mut buffer = String::with_capacity(256);
    let memory = buffer.as_ptr();
    for _ in 0..16 {
        buffer.clear();
        layout.write_to(&event, &mut buffer).unwrap();
        assert_eq!(buffer, expected);
        assert_eq!(buffer.as_ptr(), memory);
    }
    assert_eq!(event.fields[0].value, LogValue::I32(7));
    assert_eq!(event.field("Count"), Some(&LogValue::I32(8)));
    assert_eq!(event.field("count"), None);
    struct Reject;
    impl std::fmt::Write for Reject {
        fn write_str(&mut self, _: &str) -> std::fmt::Result {
            Err(std::fmt::Error)
        }
    }
    assert!(layout.write_to(&event, &mut Reject).is_err());

    assert!(
        matches!(event.field("NegativeZero"), Some(LogValue::F64(value)) if value.to_bits() == (-0.0f64).to_bits())
    );
    assert_eq!(
        LogLayout::compile("$${message}").unwrap().render(&event),
        "${message}"
    );
    assert_eq!(LogLayout::compile("é${unknown}").unwrap_err().offset, 2);
    for invalid in [
        "${",
        "${}",
        "${event-properties:item=}",
        "${message:unknown}",
    ] {
        assert!(LogLayout::compile(invalid).is_err());
    }
}

#[test]
fn every_numeric_width_survives_conversion_and_layout_rendering() {
    let cases = [
        (LogValue::from(true), LogValue::Bool(true), "true"),
        (LogValue::from(i8::MIN), LogValue::I8(i8::MIN), "-128"),
        (LogValue::from(i16::MIN), LogValue::I16(i16::MIN), "-32768"),
        (
            LogValue::from(i32::MIN),
            LogValue::I32(i32::MIN),
            "-2147483648",
        ),
        (
            LogValue::from(i64::MIN),
            LogValue::I64(i64::MIN),
            "-9223372036854775808",
        ),
        (LogValue::from(u8::MAX), LogValue::U8(u8::MAX), "255"),
        (LogValue::from(u16::MAX), LogValue::U16(u16::MAX), "65535"),
        (
            LogValue::from(u32::MAX),
            LogValue::U32(u32::MAX),
            "4294967295",
        ),
        (
            LogValue::from(u64::MAX),
            LogValue::U64(u64::MAX),
            "18446744073709551615",
        ),
        (LogValue::from(1.25f32), LogValue::F32(1.25), "1.25"),
        (LogValue::from(-0.0f64), LogValue::F64(-0.0), "-0"),
    ];
    let mut event = event_with_fields(1);
    let single = LogLayout::compile("${event-properties:item=Value}").unwrap();
    let combined = LogLayout::compile("[${event-properties:item=Value}]").unwrap();
    for (value, variant, expected) in cases {
        event.fields = vec![field("Value", value)];
        assert_eq!(event.field("Value"), Some(&variant));
        assert_eq!(single.render(&event), expected);
        assert_eq!(combined.render(&event), format!("[{expected}]"));
        let mut output = String::new();
        single.write_to(&event, &mut output).unwrap();
        assert_eq!(output, expected);
    }
    let nan32 = f32::from_bits(0x7fc0_1234);
    let nan64 = f64::from_bits(0x7ff8_0000_0000_1234);
    assert!(matches!(LogValue::from(nan32), LogValue::F32(v) if v.to_bits() == nan32.to_bits()));
    assert!(matches!(LogValue::from(nan64), LogValue::F64(v) if v.to_bits() == nan64.to_bits()));
    assert!(
        matches!(LogValue::from(-0.0f64), LogValue::F64(v) if v.to_bits() == (-0.0f64).to_bits())
    );
}

struct StructuredRecording {
    gate: Task<()>,
    entered: std::sync::mpsc::Sender<()>,
    entries: Arc<Mutex<Vec<StructuredLogEvent>>>,
    lines: Arc<Mutex<Vec<String>>>,
    layout: LogLayout,
    buffer: String,
}

impl LogTarget<StructuredLogEvent> for StructuredRecording {
    async fn write_batch(&mut self, entries: &[StructuredLogEvent]) -> Result<(), TaskError> {
        if self.entries.lock().is_empty() {
            self.entered
                .send(())
                .map_err(|_| TaskError::fault("test observer gone"))?;
            self.gate.observe().await?;
        }
        let mut lines = self.lines.lock();
        for entry in entries {
            self.buffer.clear();
            self.layout
                .write_to(entry, &mut self.buffer)
                .map_err(|_| TaskError::fault("format"))?;
            lines.push(self.buffer.clone());
        }
        self.entries.lock().extend_from_slice(entries);
        Ok(())
    }
}

#[test]
fn structured_records_reuse_bounded_queue_filter_and_async_barriers() {
    let scheduler = scheduler();
    let gate = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let entries = Arc::new(Mutex::new(Vec::new()));
    let lines = Arc::new(Mutex::new(Vec::new()));
    let queue = QueuedLogger::<StructuredLogEvent>::new(
        &scheduler,
        StructuredRecording {
            gate: gate.task(),
            entered,
            entries: Arc::clone(&entries),
            lines: Arc::clone(&lines),
            layout: LogLayout::compile("${level}:${event-id}:${event-properties:item=Count}")
                .unwrap(),
            buffer: String::with_capacity(64),
        },
        size(257),
        size(32),
    )
    .unwrap();
    let options = LoggerFilterOptions::new(LogLevel::Debug);
    let bound = options.bind(&queue, "Game", None, "Network");
    assert_eq!(
        bound.try_log_with(LogLevel::Trace, || panic!("disabled")),
        FilteredWrite::Filtered
    );
    assert_eq!(
        bound.try_log_with(LogLevel::None, || panic!("none")),
        FilteredWrite::Filtered
    );
    assert_eq!(
        bound.try_log_with(LogLevel::Debug, || payload(0)),
        FilteredWrite::Queue(QueueWrite::Accepted)
    );
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            bound.try_log_with(LogLevel::Critical, || panic!("capture"));
        }))
        .is_err()
    );
    std::thread::scope(|scope| {
        for lane in 0..8 {
            let bound = bound.clone();
            scope.spawn(move || {
                for n in 0..125 {
                    let level = if n % 2 == 0 {
                        LogLevel::Critical
                    } else {
                        LogLevel::Information
                    };
                    let _ = bound.try_log_with(level, || payload(1 + lane * 125 + n));
                }
            });
        }
    });
    assert_eq!(queue.pending_count(), 257);
    assert_eq!(queue.dropped_count(), 744);
    assert_eq!(
        bound.try_log_with(LogLevel::Error, || panic!("full capture")),
        FilteredWrite::Queue(QueueWrite::Full)
    );
    let flush = queue.flush();
    let close = queue.shutdown();
    assert_eq!(
        bound.try_log_with(LogLevel::Critical, || panic!("closing capture")),
        FilteredWrite::Queue(QueueWrite::Closed)
    );
    gate.try_set_result(());
    wait(flush).unwrap();
    wait(close.observe()).unwrap();
    assert_eq!(queue.pending_count(), 0);
    assert_eq!(queue.dropped_count(), 745);
    let entries = entries.lock();
    assert_eq!(entries.len(), 257);
    assert_eq!(entries[0].level, LogLevel::Debug);
    assert!(
        entries[1..]
            .iter()
            .all(|e| Arc::ptr_eq(&e.category, &entries[0].category))
    );
    let mut identities = entries
        .iter()
        .map(|event| event.event_id.id)
        .collect::<Vec<_>>();
    identities.sort_unstable();
    identities.dedup();
    assert_eq!(identities.len(), 257);
    assert_eq!(lines.lock().len(), 257);
    assert_eq!(lines.lock()[0], "Debug:0:1");
}

#[test]
fn structured_target_failure_and_shutdown_release_same_accounting() {
    struct Fault;
    impl LogTarget<StructuredLogEvent> for Fault {
        async fn write_batch(&mut self, _: &[StructuredLogEvent]) -> Result<(), TaskError> {
            Err(TaskError::fault("structured output failed"))
        }
    }
    let scheduler = scheduler();
    let queue = QueuedLogger::new(&scheduler, Fault, size(16), size(4)).unwrap();
    assert_eq!(queue.try_log(event_with_fields(1)), QueueWrite::Accepted);
    let stopped = queue.shutdown();
    let error = wait(queue.flush()).unwrap_err();
    assert_eq!(error.to_string(), "structured output failed");
    assert_eq!(wait(stopped.observe()).unwrap_err(), error);
    assert_eq!(queue.pending_count(), 0);
}

#[test]
#[ignore = "local timing; not a CI benchmark"]
fn local_compiled_layout_cost() {
    use std::{hint::black_box, time::Instant};
    let event = event_with_fields(7);
    let pattern = "${level} ${logger} ${event-id} ${message} ${event-properties:item=Unsigned} ${event-properties:item=Count}";
    let layout = LogLayout::compile(pattern).unwrap();
    let mut samples = [[0.0; 9]; 2];
    let mut output = String::with_capacity(256);
    for (sample, _) in (0..9).enumerate() {
        for parse in [sample % 2 == 0, sample % 2 != 0] {
            let start = Instant::now();
            for _ in 0..65536 {
                output.clear();
                if parse {
                    LogLayout::compile(black_box(pattern))
                        .unwrap()
                        .write_to(black_box(&event), &mut output)
                        .unwrap();
                } else {
                    black_box(&layout)
                        .write_to(black_box(&event), &mut output)
                        .unwrap();
                }
                black_box(&output);
            }
            samples[usize::from(!parse)][sample] = start.elapsed().as_secs_f64() * 1e9 / 65536.;
        }
    }
    for series in &mut samples {
        series.sort_by(f64::total_cmp);
    }
    println!(
        "parse+writes {:.3} ns, compiled {:.3} ns",
        samples[0][4], samples[1][4]
    );
}

#[test]
fn rendered_metadata_size_preserves_empty_repeated_and_unicode_text() {
    let mut event = event_with_fields(i32::MIN);
    event.message = "Йог 🧊".repeat(256);
    event.event_id.name = None;
    event.error = None;
    event.template = None;
    let layout = LogLayout::compile(
        "$${level} ${logger}:${event-id} ${message}/${message} ${event-name}${exception}${message-template}",
    ).unwrap();
    // The formatting route is unchanged, including repeats, Unicode bytes,
    // a signed minimum ID and missing optional text.
    let mut expected = String::new();
    layout.write_to(&event, &mut expected).unwrap();
    let rendered = layout.render(&event);
    assert_eq!(rendered, expected);
    assert_eq!(rendered.capacity(), rendered.len());

    let layout =
        LogLayout::compile("${event-properties:item=Empty}/${event-properties:item=Count}")
            .unwrap();
    assert_eq!(layout.render(&event), format!("null/{}", i32::MIN + 1));
    let layout = LogLayout::compile("").unwrap();
    assert_eq!(layout.render(&event).capacity(), 0);
}

#[test]
fn every_single_renderer_matches_the_streaming_path() {
    let mut event = event_with_fields(21);
    for id in [i32::MIN, -1, 0, 1, 9, 10, i32::MAX] {
        event.event_id.id = id;
        for pattern in [
            "",
            "literal",
            "${level}",
            "${logger}",
            "${message}",
            "${event-id}",
            "${event-name}",
            "${exception}",
            "${message-template}",
            "${event-properties:item=Text}",
            "${event-properties:item=Missing}",
            "${event-properties:item=Empty}",
            "${event-properties:item=Signed}",
            "${event-properties:item=Unsigned}",
            "${event-properties:item=NegativeZero}",
            "${event-properties:item=Float}",
            "${event-properties:item=Alive}",
        ] {
            let layout = LogLayout::compile(pattern).unwrap();
            let mut expected = String::new();
            layout.write_to(&event, &mut expected).unwrap();
            assert_eq!(layout.render(&event), expected, "{pattern}/{id}");
        }
        event.event_id.name = None;
        event.error = None;
        event.template = None;
    }
}

#[test]
#[ignore = "local timing; compare owned render with previous String::new path"]
fn local_owned_layout_cost() {
    use std::{hint::black_box, time::Instant};
    let mut event = event_with_fields(21);
    for (label, bytes, pattern) in [
        (
            "metadata32",
            32,
            "${level} [${logger}] ${event-id}:${event-name} ${message} ${exception} ${message-template}",
        ),
        (
            "metadata256",
            256,
            "${level} [${logger}] ${event-id}:${event-name} ${message} ${exception} ${message-template}",
        ),
        (
            "metadata4096",
            4096,
            "${level} [${logger}] ${event-id}:${event-name} ${message} ${exception} ${message-template}",
        ),
        ("message", 32, "${message}"),
        ("field", 32, "${event-properties:item=Count}"),
        ("literal", 32, "constant"),
    ] {
        event.message = "x".repeat(bytes);
        let layout = LogLayout::compile(pattern).unwrap();
        let mut old = Vec::new();
        let mut new = Vec::new();
        for run in 0..7 {
            let measure = |legacy| {
                let start = Instant::now();
                for _ in 0..65536 {
                    let output = if legacy {
                        let mut output = String::new();
                        black_box(&layout)
                            .write_to(black_box(&event), &mut output)
                            .unwrap();
                        output
                    } else {
                        black_box(&layout).render(black_box(&event))
                    };
                    black_box(output);
                }
                start.elapsed().as_nanos() as f64 / 65536.0
            };
            if run % 2 == 0 {
                old.push(measure(true));
                new.push(measure(false));
            } else {
                new.push(measure(false));
                old.push(measure(true));
            }
        }
        old.sort_by(f64::total_cmp);
        new.sort_by(f64::total_cmp);
        eprintln!("{label}: old {:.2} ns, sized {:.2} ns", old[3], new[3]);
    }
}
