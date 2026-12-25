use std::{panic::catch_unwind, sync::Mutex};
use yog_logging::{Level, set_forwarder};

static DELIVERED: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

fn failing(level: Level, message: &str) {
    if message == "failed" {
        panic!("forwarder failed");
    }
    capture(level, message);
}

fn capture(level: Level, message: &str) {
    DELIVERED.lock().unwrap().push((level, message.to_owned()));
}

#[test]
fn a_panicking_startup_forwarder_preserves_pending_records_for_retry() {
    yog_logging::info!("first");
    yog_logging::warn!("failed");
    yog_logging::error!("pending one");
    yog_logging::info!("pending two");

    let panic = catch_unwind(|| set_forwarder(failing)).unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"forwarder failed"));
    yog_logging::warn!("after failure");
    set_forwarder(capture);
    yog_logging::info!("running");

    assert_eq!(
        *DELIVERED.lock().unwrap(),
        [
            (Level::Info, "first".into()),
            (Level::Error, "pending one".into()),
            (Level::Info, "pending two".into()),
            (Level::Warn, "after failure".into()),
            (Level::Info, "running".into()),
        ]
    );
}
