use std::{
    future::Future,
    num::NonZeroUsize,
    pin::pin,
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use yog_script_runtime::{
    BoundedChannelFullMode as Mode, CancellationSource, CancellationToken, Channel, DriverPlan,
    Scheduler, SchedulerPlan, TaskError, TaskStatus, TryWriteError,
};
use yog_sync::Arc;

struct ThreadWake(thread::Thread);
impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(value) => return value,
            Poll::Pending => {
                let left = deadline.saturating_duration_since(Instant::now());
                assert!(!left.is_zero(), "channel wakeup timed out");
                thread::park_timeout(left);
            }
        }
    }
}

fn bounded<T>(capacity: usize, mode: Mode) -> Channel<T> {
    Channel::bounded(NonZeroUsize::new(capacity).unwrap(), mode)
}

fn scheduler() -> Scheduler {
    Scheduler::from_plan(SchedulerPlan::new(
        NonZeroUsize::new(2).unwrap(),
        DriverPlan::Compute,
    ))
    .unwrap()
}

#[test]
fn bounded_modes_and_completion_preserve_admission_order() {
    for (mode, expected) in [
        (Mode::Wait, vec![1, 2]),
        (Mode::DropNewest, vec![1, 3]),
        (Mode::DropOldest, vec![2, 3]),
        (Mode::DropWrite, vec![1, 2]),
    ] {
        let channel = bounded(2, mode);
        let writer = channel.writer();
        let reader = channel.reader();
        assert_eq!(writer.try_write(1), Ok(()));
        assert_eq!(writer.try_write(2), Ok(()));
        assert_eq!(
            writer.try_write(3),
            if mode == Mode::Wait {
                Err(TryWriteError::Full(3))
            } else {
                Ok(())
            }
        );
        assert_eq!(reader.count(), 2);
        let completion = reader.completion();
        assert!(writer.complete());
        assert!(!writer.complete());
        assert_eq!(writer.try_write(4), Err(TryWriteError::Closed(4)));
        assert_eq!(completion.status(), TaskStatus::Pending);
        for value in expected {
            assert_eq!(wait(reader.read()).unwrap(), value);
        }
        assert!(!wait(reader.wait_to_read()));
        assert_eq!(wait(reader.read_next()), None);
        assert!(wait(reader.read()).is_err());
        assert!(wait(completion.observe()).is_ok());
    }
}

#[test]
fn suspended_operations_cancel_without_losing_accepted_items() {
    let channel = bounded(1, Mode::Wait);
    let writer = channel.writer();
    let reader = channel.reader();
    let token_source = CancellationSource::new();
    let token = token_source.token();
    assert_eq!(writer.try_write(10), Ok(()));
    let mut send = pin!(writer.write_cancellable(20, &token));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(send.as_mut().poll(&mut cx).is_pending());
    token_source.cancel();
    assert_eq!(
        send.as_mut().poll(&mut cx),
        Poll::Ready(Err(TaskError::Cancelled))
    );
    assert_eq!(reader.try_read(), Some(10));
    assert_eq!(reader.try_read(), None);
    assert_eq!(
        wait(writer.write_cancellable(30, &token)),
        Err(TaskError::Cancelled)
    );
    assert_eq!(reader.count(), 0);
    assert_eq!(writer.try_write(40), Ok(()));
    assert_eq!(
        wait(reader.read_cancellable(&token)),
        Err(TaskError::Cancelled)
    );
    assert_eq!(reader.try_read(), Some(40));
    let fresh = CancellationSource::new();
    let token = fresh.token();
    let mut read = pin!(reader.read_cancellable(&token));
    assert!(read.as_mut().poll(&mut cx).is_pending());
    let mut ready = pin!(reader.wait_to_read_cancellable(&token));
    assert!(ready.as_mut().poll(&mut cx).is_pending());
    fresh.cancel();
    assert_eq!(
        read.as_mut().poll(&mut cx),
        Poll::Ready(Err(TaskError::Cancelled))
    );
    assert_eq!(
        ready.as_mut().poll(&mut cx),
        Poll::Ready(Err(TaskError::Cancelled))
    );
    writer.try_write(77).unwrap();
    assert_eq!(
        wait(reader.read_cancellable(&CancellationToken::none())),
        Ok(77)
    );
}

#[test]
fn wakes_waiting_readers_and_writers_on_close_and_room() {
    let channel = bounded(1, Mode::Wait);
    let writer = channel.writer();
    let reader = channel.reader();
    let mut cx = Context::from_waker(Waker::noop());
    let mut readiness = pin!(reader.wait_to_read());
    assert!(readiness.as_mut().poll(&mut cx).is_pending());
    writer.try_write(1).unwrap();
    assert_eq!(readiness.as_mut().poll(&mut cx), Poll::Ready(true));
    let mut pending = pin!(writer.write(2));
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    assert_eq!(reader.try_read(), Some(1));
    assert_eq!(pending.as_mut().poll(&mut cx), Poll::Ready(Ok(())));
    let mut rejected = pin!(writer.write(3));
    assert!(rejected.as_mut().poll(&mut cx).is_pending());
    writer.complete();
    assert!(matches!(
        rejected.as_mut().poll(&mut cx),
        Poll::Ready(Err(_))
    ));
    assert_eq!(reader.try_read(), Some(2));
    assert_eq!(reader.try_read(), None);

    let empty = bounded::<i32>(1, Mode::Wait);
    let r = empty.reader();
    let mut reading = pin!(r.read_next());
    assert!(reading.as_mut().poll(&mut cx).is_pending());
    empty.writer().complete();
    assert_eq!(reading.as_mut().poll(&mut cx), Poll::Ready(None));
    assert!(r.completion().is_completed_successfully());
}

#[test]
fn many_producers_and_consumers_share_only_the_two_scheduler_workers() {
    let scheduler = scheduler();
    let channel = bounded(17, Mode::Wait);
    let reader = channel.reader();
    let writer = channel.writer();
    let mut readers = Vec::new();
    for _ in 0..4 {
        let reader = reader.clone();
        readers.push(
            scheduler
                .spawn(async move {
                    let mut values = Vec::new();
                    while let Some(value) = reader.read_next().await {
                        values.push(value);
                        assert!(reader.count() <= 17);
                    }
                    values
                })
                .task(),
        );
    }
    let mut writers = Vec::new();
    for producer in 0..8 {
        let writer = writer.clone();
        writers.push(
            scheduler
                .spawn_fallible(async move {
                    let worker = thread::current().id();
                    for index in 0..1024 {
                        writer.write(producer * 1024 + index).await?;
                    }
                    Ok(worker)
                })
                .task(),
        );
    }
    let mut worker_ids = std::collections::HashSet::new();
    for task in writers {
        worker_ids.insert(*wait(task.observe()).unwrap());
    }
    assert!(worker_ids.len() <= 2);
    writer.complete();
    let mut values = Vec::new();
    for task in readers {
        values.extend(wait(task.observe()).unwrap().iter().copied());
    }
    values.sort_unstable();
    assert_eq!(values, (0..8192).collect::<Vec<_>>());
    assert_eq!(reader.count(), 0);
    assert!(wait(reader.completion().observe()).is_ok());
}

#[test]
fn unbounded_nonclone_values_move_once_and_fifo_is_exact() {
    struct Owned(Box<usize>);
    let channel = Channel::unbounded();
    let writer = channel.writer();
    let reader = channel.reader();
    for index in 0..1024 {
        assert!(writer.try_write(Owned(Box::new(index))).is_ok());
    }
    writer.complete();
    for index in 0..1024 {
        assert_eq!(*reader.try_read().unwrap().0, index);
    }
    assert!(reader.try_read().is_none());
    assert!(reader.completion().is_completed_successfully());
}

#[test]
fn dropping_overflow_payload_can_reenter_channel_without_deadlock() {
    struct Payload(Option<Box<dyn FnOnce()>>);
    impl Drop for Payload {
        fn drop(&mut self) {
            if let Some(action) = self.0.take() {
                action();
            }
        }
    }
    for mode in [Mode::DropNewest, Mode::DropOldest, Mode::DropWrite] {
        let channel = bounded(1, mode);
        let reader = channel.reader();
        let writer = channel.writer();
        let observed = reader.clone();
        assert!(
            writer
                .try_write(Payload(Some(Box::new(move || {
                    assert_eq!(observed.count(), 1);
                }))))
                .is_ok()
        );
        let observed = reader.clone();
        assert!(
            writer
                .try_write(Payload(Some(Box::new(move || {
                    assert_eq!(observed.count(), 1);
                }))))
                .is_ok()
        );
        // The surviving value is disposed after removing its callback.
        let mut item = reader.try_read().unwrap();
        item.0 = None;
    }
}

#[test]
fn dropped_suspended_send_does_not_leave_a_ghost_value() {
    let channel = bounded(1, Mode::Wait);
    let writer = channel.writer();
    let reader = channel.reader();
    writer.try_write(Box::new(1)).unwrap();
    {
        let mut future = pin!(writer.write(Box::new(2)));
        assert!(
            future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
    }
    assert_eq!(*reader.try_read().unwrap(), 1);
    writer.try_write(Box::new(3)).unwrap();
    assert_eq!(*reader.try_read().unwrap(), 3);
    assert!(reader.try_read().is_none());
}

#[test]
fn close_races_admission_and_drain_without_stranding_waiters() {
    let scheduler = scheduler();
    for _ in 0..256 {
        let channel = bounded(1, Mode::Wait);
        let writer = channel.writer();
        let reader = channel.reader();
        writer.try_write(-1).unwrap();
        let pending = writer.clone();
        let write = scheduler
            .spawn_fallible(async move { pending.write(1).await })
            .task();
        let pending = reader.clone();
        let read = scheduler
            .spawn_fallible(async move { pending.read().await })
            .task();
        writer.complete();
        assert_eq!(*wait(read.observe()).unwrap(), -1);
        let outcome = wait(write.observe());
        let next = reader.try_read();
        assert_eq!(next, if outcome.is_ok() { Some(1) } else { None });
        assert!(wait(reader.completion().observe()).is_ok());
    }
}

#[test]
#[ignore = "local measured MPMC throughput, not a CI assertion"]
fn measure_channel_throughput() {
    let scheduler = scheduler();
    const PER_WRITER: u64 = 16_384;
    const WRITERS: u64 = 4;
    for capacity in [1, 64, 1024] {
        let mut samples = Vec::new();
        for _ in 0..7 {
            let channel = bounded(capacity, Mode::Wait);
            let reader = channel.reader();
            let writer = channel.writer();
            let start = Instant::now();
            let readers: Vec<_> = (0..4)
                .map(|_| {
                    let reader = reader.clone();
                    scheduler
                        .spawn(async move {
                            let mut count = 0u64;
                            let mut sum = 0u64;
                            while let Some(value) = reader.read_next().await {
                                count += 1;
                                sum += value;
                            }
                            (count, sum)
                        })
                        .task()
                })
                .collect();
            let writers: Vec<_> = (0..WRITERS)
                .map(|producer| {
                    let writer = writer.clone();
                    scheduler
                        .spawn_fallible(async move {
                            for index in 0..PER_WRITER {
                                writer.write(producer * PER_WRITER + index).await?;
                            }
                            Ok(())
                        })
                        .task()
                })
                .collect();
            for writer in writers {
                wait(writer.observe()).unwrap();
            }
            writer.complete();
            let mut count = 0;
            let mut sum = 0;
            for reader in readers {
                let outcome = wait(reader.observe()).unwrap();
                count += outcome.0;
                sum += outcome.1;
            }
            let elapsed = start.elapsed().as_secs_f64();
            let items = WRITERS * PER_WRITER;
            assert_eq!(count, items);
            assert_eq!(sum, items * (items - 1) / 2);
            samples.push(items as f64 / elapsed / 1e6);
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "capacity {capacity}: {:.3} M items/s (4 producers, 4 consumers, 2 workers)",
            samples[3]
        );
    }
}

#[test]
fn first_completion_observer_cannot_miss_concurrent_closure_or_drain() {
    for index in 0..256 {
        let channel = Channel::<i32>::create_bounded(1, Mode::Wait).unwrap();
        let writer = channel.writer();
        let reader = channel.reader();
        if index % 2 == 0 {
            writer.try_write(7).unwrap();
        }
        let barrier = Arc::new(std::sync::Barrier::new(3));
        thread::scope(|scope| {
            let one = Arc::clone(&barrier);
            let observed = reader.clone();
            let first = scope.spawn(move || {
                one.wait();
                let completion = observed.completion();
                wait(completion.observe()).unwrap();
                completion
            });
            let two = Arc::clone(&barrier);
            let ending = reader.clone();
            let close = scope.spawn(move || {
                two.wait();
                writer.complete();
                if index % 2 == 0 {
                    assert_eq!(ending.try_read(), Some(7));
                }
            });
            barrier.wait();
            let another = reader.completion();
            wait(another.observe()).unwrap();
            close.join().unwrap();
            let first = first.join().unwrap();
            assert!(first.is_completed_successfully());
            assert!(reader.completion().is_completed_successfully());
        });
    }
}
