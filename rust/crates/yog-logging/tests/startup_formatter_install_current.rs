use std::{
    fmt::{Display, Formatter},
    sync::Mutex,
    thread,
};
use yog_logging::{Level, ProcessLog, install_current};

static LOG: Mutex<Option<ProcessLog>> = Mutex::new(None);
static DELIVERED: Mutex<Vec<(Level, String, thread::ThreadId)>> = Mutex::new(Vec::new());

fn capture(level: Level, message: &str) {
    DELIVERED
        .lock()
        .unwrap()
        .push((level, message.to_owned(), thread::current().id()));
}

struct InstallsQueue;
impl Display for InstallsQueue {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let log = install_current(capture).unwrap();
        *LOG.lock().unwrap() = Some(log);
        f.write_str("formatted once")
    }
}

#[test]
fn startup_formatter_installs_the_real_shared_runtime_queue() {
    yog_logging::info!("buffered");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .build()
        .unwrap();
    let producer = thread::current().id();
    runtime.block_on(async {
        yog_logging::error!("{InstallsQueue}");
        yog_logging::warn!("running");
        let log = LOG.lock().unwrap().take().unwrap();
        log.shutdown().await.unwrap();
    });
    let entries = DELIVERED.lock().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(
        (&entries[0].0, entries[0].1.as_str()),
        (&Level::Info, "buffered")
    );
    assert_eq!(
        (&entries[1].0, entries[1].1.as_str()),
        (&Level::Error, "formatted once")
    );
    assert_eq!(
        (&entries[2].0, entries[2].1.as_str()),
        (&Level::Warn, "running")
    );
    assert!(entries.iter().all(|entry| entry.2 != producer));
}
