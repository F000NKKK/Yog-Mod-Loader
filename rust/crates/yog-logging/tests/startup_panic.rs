use std::{
    fmt::{Display, Formatter},
    panic::catch_unwind,
    sync::Mutex,
};
use yog_logging::{Level, install_current};

static ENTRIES: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

struct Broken;

impl Display for Broken {
    fn fmt(&self, _: &mut Formatter<'_>) -> std::fmt::Result {
        panic!("broken formatter");
    }
}

fn target(level: Level, message: &str) {
    ENTRIES.lock().unwrap().push((level, message.to_owned()));
}

#[test]
fn startup_formatter_panic_does_not_disable_process_logging() {
    yog_logging::info!("before");
    let panic = catch_unwind(|| yog_logging::warn!("{Broken}")).unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"broken formatter"));
    yog_logging::info!("after");
    for index in 0..254 {
        yog_logging::info!("startup {index}");
    }
    // The failed formatting did not consume capacity, and a full buffer
    // must not invoke even a broken formatter.
    yog_logging::error!("{Broken}");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .build()
        .unwrap();
    runtime.block_on(async {
        let log = install_current(target).expect("startup remains usable after formatter panic");
        yog_logging::warn!("running");
        log.shutdown().await.unwrap();
    });
    let entries = ENTRIES.lock().unwrap();
    assert_eq!(entries.len(), 257);
    assert_eq!(entries[0], (Level::Info, "before".to_owned()));
    assert_eq!(entries[1], (Level::Info, "after".to_owned()));
    for (index, entry) in entries[2..256].iter().enumerate() {
        assert_eq!(*entry, (Level::Info, format!("startup {index}")));
    }
    assert_eq!(entries[256], (Level::Warn, "running".to_owned()));
}
