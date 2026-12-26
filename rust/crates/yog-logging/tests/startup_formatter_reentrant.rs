use std::{
    fmt::{Display, Formatter},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use yog_logging::{Level, set_forwarder};

static DELIVERED: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());
static NESTED: AtomicUsize = AtomicUsize::new(0);

fn capture(level: Level, message: &str) {
    DELIVERED.lock().unwrap().push((level, message.to_owned()));
}

struct Nested;
impl Display for Nested {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        NESTED.fetch_add(1, Ordering::SeqCst);
        f.write_str("nested")
    }
}

struct InstallsRoute;
impl Display for InstallsRoute {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        yog_logging::warn!("{Nested}");
        set_forwarder(capture);
        f.write_str("formatted once")
    }
}

#[test]
fn startup_formatter_can_install_the_route_without_holding_admission_lock() {
    yog_logging::info!("buffered");
    let (done, completed) = mpsc::channel();
    let producer = thread::spawn(move || {
        yog_logging::error!("{InstallsRoute}");
        done.send(()).unwrap();
    });
    completed
        .recv_timeout(Duration::from_secs(2))
        .expect("formatter blocked installing host route");
    producer.join().unwrap();
    yog_logging::warn!("running");
    assert_eq!(NESTED.load(Ordering::SeqCst), 0);
    assert_eq!(
        *DELIVERED.lock().unwrap(),
        [
            (Level::Info, "buffered".into()),
            (Level::Error, "formatted once".into()),
            (Level::Warn, "running".into()),
        ]
    );
}
