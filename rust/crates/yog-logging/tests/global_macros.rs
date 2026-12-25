use std::{
    fmt::{Display, Formatter},
    sync::{
        Condvar, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread::ThreadId,
    time::Duration,
};
use yog_logging::{Level, install_current};

struct Capture {
    entered: (Mutex<bool>, Condvar),
    release: (Mutex<bool>, Condvar),
    entries: Mutex<Vec<(Level, String, ThreadId)>>,
}

static CAPTURE: OnceLock<Capture> = OnceLock::new();
static FORMATTED: AtomicUsize = AtomicUsize::new(0);

struct Counted;
impl Display for Counted {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        FORMATTED.fetch_add(1, Ordering::Relaxed);
        f.write_str("should be dropped")
    }
}

fn target(level: Level, message: &str) {
    let capture = CAPTURE.get().unwrap();
    if message == "startup" {
        *capture.entered.0.lock().unwrap() = true;
        capture.entered.1.notify_one();
        let released = capture
            .release
            .1
            .wait_timeout_while(
                capture.release.0.lock().unwrap(),
                Duration::from_secs(5),
                |ready| !*ready,
            )
            .unwrap();
        assert!(*released.0);
    }
    capture
        .entries
        .lock()
        .unwrap()
        .push((level, message.to_owned(), std::thread::current().id()));
}

#[test]
fn legacy_macros_admit_without_writing_and_drain_once_at_exit() {
    CAPTURE
        .set(Capture {
            entered: (Mutex::new(false), Condvar::new()),
            release: (Mutex::new(false), Condvar::new()),
            entries: Mutex::new(Vec::new()),
        })
        .ok()
        .unwrap();
    yog_logging::info!("startup");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .build()
        .unwrap();
    let log = runtime.block_on(async { install_current(target).unwrap() });
    let capture = CAPTURE.get().unwrap();
    let (entered, _) = capture
        .entered
        .1
        .wait_timeout_while(
            capture.entered.0.lock().unwrap(),
            Duration::from_secs(5),
            |ready| !*ready,
        )
        .unwrap();
    assert!(*entered);
    drop(entered);
    let producer = std::thread::current().id();
    for index in 0..8191 {
        yog_logging::warn!("record {index}");
    }
    yog_logging::error!("{Counted}");
    assert_eq!(FORMATTED.load(Ordering::Relaxed), 0);
    assert!(capture.entries.lock().unwrap().is_empty());
    *capture.release.0.lock().unwrap() = true;
    capture.release.1.notify_one();
    runtime.block_on(log.shutdown()).unwrap();
    let entries = capture.entries.lock().unwrap();
    assert_eq!(entries.len(), 8192);
    assert_eq!(entries[0].0, Level::Info);
    assert_eq!(entries[0].1, "startup");
    for (index, (level, message, writer)) in entries.iter().skip(1).enumerate() {
        assert_eq!(*level, Level::Warn);
        assert_eq!(message, &format!("record {index}"));
        assert_ne!(*writer, producer);
    }
    drop(entries);
    yog_logging::error!("{Counted}");
    assert_eq!(FORMATTED.load(Ordering::Relaxed), 0);
}
