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
static ENTERED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static RELEASE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static FORMATTED: AtomicUsize = AtomicUsize::new(0);

fn capture(level: Level, message: &str) {
    DELIVERED.lock().unwrap().push((level, message.to_owned()));
}

struct Slow;
impl Display for Slow {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        *ENTERED.0.lock().unwrap() = true;
        ENTERED.1.notify_one();
        let (released, _) = RELEASE
            .1
            .wait_timeout_while(RELEASE.0.lock().unwrap(), Duration::from_secs(5), |ready| {
                !*ready
            })
            .unwrap();
        assert!(*released);
        f.write_str("slow")
    }
}

struct Counted;
impl Display for Counted {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        FORMATTED.fetch_add(1, Ordering::SeqCst);
        f.write_str("discard")
    }
}

#[test]
fn route_installation_does_not_wait_for_a_suspended_startup_formatter() {
    yog_logging::info!("buffered");
    let producer = thread::spawn(|| yog_logging::error!("{Slow}"));
    let (entered, _) = ENTERED
        .1
        .wait_timeout_while(ENTERED.0.lock().unwrap(), Duration::from_secs(2), |ready| {
            !*ready
        })
        .unwrap();
    assert!(*entered);
    drop(entered);
    yog_logging::warn!("{Counted}");
    assert_eq!(FORMATTED.load(Ordering::SeqCst), 0);
    let (done, completed) = mpsc::channel();
    let installer = thread::spawn(move || {
        set_forwarder(capture);
        done.send(()).unwrap();
    });
    completed
        .recv_timeout(Duration::from_secs(2))
        .expect("installation waited for user formatter");
    installer.join().unwrap();
    yog_logging::warn!("running");
    *RELEASE.0.lock().unwrap() = true;
    RELEASE.1.notify_one();
    producer.join().unwrap();
    assert_eq!(
        *DELIVERED.lock().unwrap(),
        [
            (Level::Info, "buffered".into()),
            (Level::Warn, "running".into()),
            (Level::Error, "slow".into()),
        ]
    );
}
