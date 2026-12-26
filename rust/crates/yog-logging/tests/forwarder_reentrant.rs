use std::{
    fmt::{Display, Formatter},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use yog_logging::{Level, set_forwarder};

static DELIVERED: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());
static WRONG_ROUTE: AtomicUsize = AtomicUsize::new(0);
static FORMATTED: AtomicUsize = AtomicUsize::new(0);
static ENTERED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static RELEASE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

struct Counted;

impl Display for Counted {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        FORMATTED.fetch_add(1, Ordering::SeqCst);
        f.write_str("should be discarded")
    }
}

fn other(_: Level, _: &str) {
    WRONG_ROUTE.fetch_add(1, Ordering::SeqCst);
}

fn forward(level: Level, message: &str) {
    if message == "startup one" {
        // A callback must not re-enter the install lock, replace the
        // reserved destination, or recursively enqueue during replay.
        set_forwarder(other);
        yog_logging::warn!("nested during replay");
        *ENTERED.0.lock().unwrap() = true;
        ENTERED.1.notify_one();
        let (released, _) = RELEASE
            .1
            .wait_timeout_while(RELEASE.0.lock().unwrap(), Duration::from_secs(5), |ready| {
                !*ready
            })
            .unwrap();
        assert!(*released);
    }
    DELIVERED.lock().unwrap().push((level, message.to_owned()));
}

#[test]
fn startup_forwarder_can_reenter_install_without_deadlock_or_reordering() {
    yog_logging::info!("startup one");
    yog_logging::error!("startup two");

    let (done, completed) = mpsc::channel();
    let installer = thread::spawn(move || {
        set_forwarder(forward);
        done.send(()).unwrap();
    });
    let (entered, _) = ENTERED
        .1
        .wait_timeout_while(ENTERED.0.lock().unwrap(), Duration::from_secs(2), |ready| {
            !*ready
        })
        .unwrap();
    assert!(*entered, "startup replay blocked inside reentrant install");
    drop(entered);

    let (competed, competitor_done) = mpsc::channel();
    let competitor = thread::spawn(move || {
        set_forwarder(other);
        competed.send(()).unwrap();
    });
    competitor_done
        .recv_timeout(Duration::from_secs(2))
        .expect("competing install blocked behind host callback");
    competitor.join().unwrap();
    yog_logging::warn!("{Counted}");
    assert_eq!(FORMATTED.load(Ordering::SeqCst), 0);
    *RELEASE.0.lock().unwrap() = true;
    RELEASE.1.notify_one();

    completed
        .recv_timeout(Duration::from_secs(2))
        .expect("startup replay blocked inside reentrant install");
    installer.join().unwrap();

    yog_logging::warn!("running");
    assert_eq!(WRONG_ROUTE.load(Ordering::SeqCst), 0);
    assert_eq!(
        *DELIVERED.lock().unwrap(),
        [
            (Level::Info, "startup one".into()),
            (Level::Error, "startup two".into()),
            (Level::Warn, "running".into()),
        ]
    );
}
