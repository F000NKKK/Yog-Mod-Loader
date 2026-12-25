use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use yog_logging::queued::{
    FilteredWrite, LogLevel, LogPayload, LoggerFilterOptions, LoggerFilterRule,
};

fn rule(provider: Option<&str>, category: Option<&str>, minimum: LogLevel) -> LoggerFilterRule {
    LoggerFilterRule::new(provider, category, Some(minimum)).unwrap()
}

fn options() -> LoggerFilterOptions {
    let mut options = LoggerFilterOptions::new(LogLevel::Information);
    options.add_rule(rule(None, Some("App"), LogLevel::Warning));
    options.add_rule(rule(None, Some("App.Network"), LogLevel::Error));
    options.add_rule(rule(Some("Game"), None, LogLevel::Debug));
    options.add_rule(rule(Some("Game"), Some("App*Network"), LogLevel::Critical));
    options.add_rule(rule(Some("Game"), Some("APP*NETWORK"), LogLevel::None));
    options.add_rule(rule(Some("Game"), Some("a*a"), LogLevel::Error));
    options.add_rule(rule(None, Some("ÄPP"), LogLevel::Debug));
    options
}

#[test]
fn same_precedence_as_system_logging() {
    let options = options();
    for (provider, alias, category, level) in [
        ("other", None, "outside", LogLevel::Information),
        ("other", None, "aPP.render", LogLevel::Warning),
        ("other", None, "app.network.tcp", LogLevel::Error),
        ("other", Some("Game"), "app.network.tcp", LogLevel::Debug),
        ("Game", None, "APP.Network", LogLevel::None),
        ("Game", None, "AppXYZNetwork", LogLevel::None),
        ("Game", None, "AppXYZNetwork.", LogLevel::Debug),
        ("game", None, "AppXYZNetwork", LogLevel::Warning),
        ("Game", None, "a", LogLevel::Debug),
        ("Game", None, "AA", LogLevel::Error),
        ("other", None, "äpp.graphics", LogLevel::Debug),
        ("other", None, "APP", LogLevel::Warning),
    ] {
        let selection = options.select(provider, alias, category);
        assert_eq!(selection.minimum(), level, "{category}");
        assert!(!selection.allows(provider, category, LogLevel::None));
    }
    assert!(LoggerFilterRule::new(None, Some("a*b*c"), None).is_err());
    let mut fallback = LoggerFilterOptions::new(LogLevel::Error);
    fallback.add_rule(LoggerFilterRule::new(None, Some("*"), None).unwrap());
    assert_eq!(
        fallback.select("any", None, "anything").minimum(),
        LogLevel::Error
    );
    // Same raw UTF-16 length, not UTF-8 bytes; last match wins.
    let mut unicode = LoggerFilterOptions::new(LogLevel::Debug);
    unicode.add_rule(rule(None, Some("é*"), LogLevel::Critical));
    unicode.add_rule(rule(None, Some("*x"), LogLevel::Warning));
    assert_eq!(
        unicode.select("any", None, "Éx").minimum(),
        LogLevel::Warning
    );
    // Existing host ABI remains exactly unchanged.
    for (level, code, threshold) in [
        (Level::Info, 0, LogLevel::Information),
        (Level::Warn, 1, LogLevel::Warning),
        (Level::Error, 2, LogLevel::Error),
    ] {
        assert_eq!(level as u32, code);
        assert_eq!(Level::from_u32(code), level);
        assert_eq!(LogLevel::from(level), threshold);
    }
}

struct PayloadTarget {
    gate: Task<()>,
    entered: std::sync::mpsc::Sender<()>,
    events: Arc<Mutex<Vec<LogEvent>>>,
}

impl LogTarget for PayloadTarget {
    async fn write_batch(&mut self, events: &[LogEvent]) -> Result<(), TaskError> {
        self.entered.send(()).unwrap();
        self.gate.observe().await?;
        self.events.lock().extend_from_slice(events);
        Ok(())
    }
}

fn payload(id: i32) -> LogPayload {
    LogPayload {
        event_id: EventId {
            id,
            name: Some("selected".into()),
        },
        message: format!("message {id}"),
        error: Some("detail".into()),
    }
}

#[test]
fn filtered_attempts_never_reserve_or_format_and_share_existing_drain() {
    let scheduler = scheduler();
    let gate = TaskCompletionSource::new();
    let (entered, observed) = std::sync::mpsc::channel();
    let events = Arc::new(Mutex::new(Vec::new()));
    let queue = QueuedLogger::new(
        &scheduler,
        PayloadTarget {
            gate: gate.task(),
            entered,
            events: Arc::clone(&events),
        },
        size(1),
        size(1),
    )
    .unwrap();
    let called = Arc::new(AtomicUsize::new(0));
    let mut options = LoggerFilterOptions::new(LogLevel::Warning);
    options.add_rule(
        LoggerFilterRule::new(Some("alias"), Some("network*"), None)
            .unwrap()
            .with_filter({
                let called = Arc::clone(&called);
                move |provider, category, level| {
                    assert_eq!(provider, "Full.Provider");
                    assert_eq!(category, "Network.Inbound");
                    called.fetch_add(1, Ordering::Relaxed);
                    level == LogLevel::Error
                }
            }),
    );
    let log = options.bind(&queue, "Full.Provider", Some("alias"), "Network.Inbound");
    let other = options.bind(&queue, "Full.Provider", None, "Other");
    // Mutating/dropping configuration does not change established bindings.
    options.add_rule(rule(Some("alias"), Some("Network*"), LogLevel::None));
    assert!(
        !options
            .bind(&queue, "Full.Provider", Some("alias"), "Network.Inbound")
            .is_enabled(Level::Error)
    );
    drop(options);
    assert_eq!(
        log.try_log_with(Level::Info, || panic!("below level")),
        FilteredWrite::Filtered
    );
    assert_eq!(called.load(Ordering::Relaxed), 0);
    assert_eq!(
        log.try_log_with(Level::Warn, || panic!("predicate rejected")),
        FilteredWrite::Filtered
    );
    assert_eq!(called.load(Ordering::Relaxed), 1);
    assert_eq!(
        log.try_log_with(Level::Error, || payload(41)),
        FilteredWrite::Queue(QueueWrite::Accepted)
    );
    observed.recv_timeout(Duration::from_secs(2)).unwrap();
    // Concurrent filtered entries and full attempts never build a payload.
    thread::scope(|scope| {
        for _ in 0..8 {
            let log = log.clone();
            let other = other.clone();
            scope.spawn(move || {
                for _ in 0..128 {
                    assert_eq!(
                        log.try_log_with(Level::Info, || panic!("filtered")),
                        FilteredWrite::Filtered
                    );
                    assert_eq!(
                        other.try_log_with(Level::Warn, || panic!("full")),
                        FilteredWrite::Queue(QueueWrite::Full)
                    );
                }
            });
        }
    });
    assert_eq!(queue.pending_count(), 1);
    assert_eq!(queue.dropped_count(), 1024);
    assert_eq!(called.load(Ordering::Relaxed), 2);
    gate.try_set_result(());
    wait(queue.flush()).unwrap();
    let recorded = events.lock();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].category, "Network.Inbound");
    assert_eq!(recorded[0].level, Level::Error);
    assert_eq!(recorded[0].event_id.id, 41);
    assert_eq!(recorded[0].message, "message 41");
    assert_eq!(recorded[0].error.as_deref(), Some("detail"));
    drop(recorded);
    wait(queue.shutdown().observe()).unwrap();
    assert_eq!(
        log.try_log_with(Level::Error, || panic!("closed")),
        FilteredWrite::Queue(QueueWrite::Closed)
    );
    assert_eq!(
        log.try_log_with(Level::Info, || panic!("filtered even closed")),
        FilteredWrite::Filtered
    );
    assert_eq!(queue.pending_count(), 0);
    assert_eq!(queue.dropped_count(), 1024);
}

#[test]
#[ignore = "local filter benchmark: release, pin to one CPU"]
fn local_disabled_filter_cost() {
    const ATTEMPTS: usize = 65536;
    let scheduler = scheduler();
    let count = Arc::new(AtomicUsize::new(0));
    let queue = QueuedLogger::new(&scheduler, Counting(count), size(1), size(1)).unwrap();
    let mut options = LoggerFilterOptions::new(LogLevel::Warning);
    for index in 0..64 {
        options.add_rule(rule(None, Some(&format!("other.{index}")), LogLevel::Error));
    }
    options.add_rule(rule(None, Some("app*network"), LogLevel::Error));
    let log = options.bind(&queue, "Game", None, "App.Internal.Network");
    let mut bound = Vec::new();
    let mut dynamic = Vec::new();
    for _ in 0..9 {
        let now = Instant::now();
        for _ in 0..ATTEMPTS {
            assert_eq!(
                std::hint::black_box(&log).try_log_with(Level::Warn, || panic!("disabled")),
                FilteredWrite::Filtered
            );
        }
        bound.push(now.elapsed().as_nanos() as f64 / ATTEMPTS as f64);
        let now = Instant::now();
        for _ in 0..ATTEMPTS {
            let filter =
                std::hint::black_box(&options).select("Game", None, "App.Internal.Network");
            assert!(!filter.allows("Game", "App.Internal.Network", LogLevel::Warning));
        }
        dynamic.push(now.elapsed().as_nanos() as f64 / ATTEMPTS as f64);
    }
    bound.sort_by(f64::total_cmp);
    dynamic.sort_by(f64::total_cmp);
    eprintln!(
        "bound disabled {:.3} ns; reselect on every attempt {:.3} ns",
        bound[4], dynamic[4]
    );
    assert_eq!(queue.pending_count(), 0);
    assert_eq!(queue.dropped_count(), 0);
    wait(queue.shutdown().observe()).unwrap();
}
