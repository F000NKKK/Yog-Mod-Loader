use std::{
    fmt::{Display, Formatter},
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
        f.write_str("admitted before installation")
    }
}

fn capture(level: Level, message: &str) {
    if message == "buffered" {
        open(&REPLAY_ENTERED);
        wait(&REPLAY_RELEASE);
    }
    DELIVERED.lock().unwrap().push((level, message.to_owned()));
}

#[test]
fn preadmitted_startup_record_joins_fifo_without_waiting_for_replay() {
    yog_logging::info!("buffered");
    let (done, completed) = mpsc::channel();
    let producer = thread::spawn(move || {
        yog_logging::error!("{Slow}");
        done.send(()).unwrap();
    });
    wait(&FORMAT_ENTERED);
    let installer = thread::spawn(|| set_forwarder(capture));
    wait(&REPLAY_ENTERED);
    open(&FORMAT_RELEASE);
    completed
        .recv_timeout(Duration::from_secs(2))
        .expect("producer waited for replay");
    producer.join().unwrap();
    yog_logging::warn!("discard during replay");
    open(&REPLAY_RELEASE);
    installer.join().unwrap();
    yog_logging::warn!("running");
    assert_eq!(
        *DELIVERED.lock().unwrap(),
        [
            (Level::Info, "buffered".into()),
            (Level::Error, "admitted before installation".into()),
            (Level::Warn, "running".into()),
        ]
    );
}
