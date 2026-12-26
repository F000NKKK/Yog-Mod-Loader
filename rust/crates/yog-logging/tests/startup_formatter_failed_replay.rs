use std::{
    fmt::{Display, Formatter},
    panic::catch_unwind,
    sync::{Condvar, Mutex, mpsc},
    thread,
    time::Duration,
};
use yog_logging::{Level, set_forwarder};

type Gate = (Mutex<bool>, Condvar);

static FORMAT_ENTERED: Gate = (Mutex::new(false), Condvar::new());
static FORMAT_RELEASE: Gate = (Mutex::new(false), Condvar::new());
static REPLAY_ENTERED: Gate = (Mutex::new(false), Condvar::new());
static REPLAY_RELEASE: Gate = (Mutex::new(false), Condvar::new());
static DELIVERED: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

fn open(gate: &Gate) {
    *gate.0.lock().unwrap() = true;
    gate.1.notify_one();
}

fn wait(gate: &Gate) {
    let (ready, _) = gate
        .1
        .wait_timeout_while(gate.0.lock().unwrap(), Duration::from_secs(5), |ready| {
            !*ready
        })
        .unwrap();
    assert!(*ready);
}

struct Slow;
impl Display for Slow {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        open(&FORMAT_ENTERED);
        wait(&FORMAT_RELEASE);
        f.write_str("admitted before retry")
    }
}

fn capture(level: Level, message: &str) {
    DELIVERED.lock().unwrap().push((level, message.to_owned()));
}

fn failing(level: Level, message: &str) {
    if message == "fail" {
        open(&REPLAY_ENTERED);
        wait(&REPLAY_RELEASE);
        panic!("host failure");
    }
    capture(level, message);
}

#[test]
fn failed_replay_restores_original_suffix_before_inflight_formatter_record() {
    yog_logging::info!("first");
    yog_logging::warn!("fail");
    yog_logging::error!("original suffix");
    let (done, completed) = mpsc::channel();
    let producer = thread::spawn(move || {
        yog_logging::error!("{Slow}");
        done.send(()).unwrap();
    });
    wait(&FORMAT_ENTERED);
    let installer = thread::spawn(|| {
        let panic = catch_unwind(|| set_forwarder(failing)).unwrap_err();
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"host failure"));
    });
    wait(&REPLAY_ENTERED);
    open(&FORMAT_RELEASE);
    completed
        .recv_timeout(Duration::from_secs(2))
        .expect("producer waited for replay");
    producer.join().unwrap();
    open(&REPLAY_RELEASE);
    installer.join().unwrap();
    yog_logging::info!("after failure");
    set_forwarder(capture);
    yog_logging::warn!("running");
    assert_eq!(
        *DELIVERED.lock().unwrap(),
        [
            (Level::Info, "first".into()),
            (Level::Error, "original suffix".into()),
            (Level::Error, "admitted before retry".into()),
            (Level::Info, "after failure".into()),
            (Level::Warn, "running".into()),
        ]
    );
}
