#![cfg(unix)]
use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

struct Supervisor(Child);
impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn signal(pid: u32, signal: i32) {
    // SAFETY: the PID is from our own supervisor or one of its reported children.
    assert_eq!(unsafe { libc::kill(pid as i32, signal) }, 0);
}

#[test]
fn crashed_worker_is_replaced_without_restarting_other_worker() {
    let child = Command::new(env!("CARGO_BIN_EXE_yog"))
        .args(["services", "supervise"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut supervisor = Supervisor(child);
    let output = supervisor.0.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Ok(event) = serde_json::from_str::<Value>(&line)
                && send.send(event).is_err()
            {
                break;
            }
        }
    });
    let mut generator = None;
    let mut compiler = None;
    let deadline = Instant::now() + Duration::from_secs(8);
    while generator.is_none() || compiler.is_none() {
        let event = receive
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if event["event"] == "ready" {
            let pid = event["pid"].as_u64().unwrap() as u32;
            match event["service"].as_str().unwrap() {
                "yog-script-generator" => generator = Some(pid),
                "yog-script-compiler" => compiler = Some(pid),
                other => panic!("unexpected service {other}"),
            }
        }
    }
    let generator = generator.unwrap();
    let compiler = compiler.unwrap();
    signal(generator, libc::SIGKILL);
    let deadline = Instant::now() + Duration::from_secs(8);
    let replacement = loop {
        let event = receive
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if event["event"] == "ready" {
            assert_ne!(
                event["service"], "yog-script-compiler",
                "unrelated worker restarted"
            );
            assert_eq!(event["service"], "yog-script-generator");
            assert_eq!(event["generation"], 2);
            break event["pid"].as_u64().unwrap() as u32;
        }
    };
    assert_ne!(generator, replacement);
    signal(compiler, 0);
    signal(supervisor.0.id(), libc::SIGTERM);
    assert!(supervisor.0.wait().unwrap().success());
    // Children are owned and reaped on intentional shutdown.
    assert_ne!(unsafe { libc::kill(replacement as i32, 0) }, 0);
    assert_ne!(unsafe { libc::kill(compiler as i32, 0) }, 0);
}
