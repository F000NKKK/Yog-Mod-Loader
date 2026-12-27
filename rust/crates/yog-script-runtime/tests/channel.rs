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

#[test]
fn eager_channel_tasks_commit_and_observe_without_a_worker() {
    let channel = bounded(1, Mode::Wait);
    let writer = channel.writer();
    let reader = channel.reader();
    let first = writer.write_task(1);
    assert!(first.is_completed_successfully());
    let second = writer.write_task(2);
    let third = writer.write_task(3);
    assert!(!second.is_completed());
    assert!(!third.is_completed());

    // A spectator may stop observing; the actual send stays registered.
    let mut spectator = Box::pin(second.observe());
    assert!(
        spectator
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    drop(spectator);

    let received = reader.read_task();
    assert!(received.is_completed_successfully());
    assert_eq!(*wait(received.observe()).unwrap(), 1);
    assert_eq!(*wait(received.observe()).unwrap(), 1);
    // Capacity is claimed in the same read transition, not on a later
    // worker poll. Complete cannot retroactively reject an admitted send.
    assert!(second.is_completed_successfully());
    assert!(!third.is_completed());
    assert!(writer.complete());
    assert!(wait(second.observe()).is_ok());
    assert!(wait(second.observe()).is_ok());
    assert!(third.is_faulted());
    assert_eq!(reader.try_read(), Some(2));
    assert_eq!(reader.try_read(), None);
    assert!(reader.completion().is_completed_successfully());
    let closed = reader.read_task();
    assert!(closed.is_faulted());
    assert!(!*wait(reader.wait_to_read_task().observe()).unwrap());
}

#[test]
fn eager_reads_receive_once_and_readiness_does_not_consume() {
    let channel = bounded(1, Mode::Wait);
    let reader = channel.reader();
    let writer = channel.writer();
    let readiness = reader.wait_to_read_task();
    let first = reader.read_task();
    let second = reader.read_task();
    assert!(!readiness.is_completed() && !first.is_completed() && !second.is_completed());
    assert!(writer.write_task(11).is_completed_successfully());
    assert!(*wait(readiness.observe()).unwrap());
    assert!(*wait(readiness.observe()).unwrap());
    assert_eq!(*wait(first.observe()).unwrap(), 11);
    assert!(!second.is_completed());
    assert_eq!(reader.try_read(), None);
    writer.try_write(22).unwrap();
    assert_eq!(*wait(second.observe()).unwrap(), 22);
    assert_eq!(*wait(second.observe()).unwrap(), 22);
    let pending = reader.read_task();
    let readiness = reader.wait_to_read_task();
    writer.complete();
    assert!(pending.is_faulted());
    assert!(!*wait(readiness.observe()).unwrap());
    assert!(reader.completion().is_completed_successfully());
}

#[test]
fn stopping_an_observing_scheduler_does_not_cancel_channel_authority() {
    let channel = Channel::<i32>::unbounded();
    let reader = channel.reader();
    let operation = reader.read_task();
    let runtime = scheduler();
    let observer = operation.clone();
    let task = runtime
        .spawn_fallible(async move { Ok(*observer.observe().await?) })
        .task();
    runtime.shutdown(Duration::from_secs(1));
    assert_eq!(wait(task.observe()).unwrap_err(), TaskError::Cancelled);
    assert!(!operation.is_completed());
    channel.writer().try_write(19).unwrap();
    assert_eq!(*wait(operation.observe()).unwrap(), 19);
    assert!(channel.writer().complete());
    // An unowned channel abandons its pending operations rather than
    // retaining an artificial worker or keeping a Task pending forever.
    let pending = {
        let abandoned = Channel::<i32>::unbounded();
        abandoned.reader().read_task()
    };
    assert_eq!(wait(pending.observe()).unwrap_err(), TaskError::Abandoned);
}

#[test]
fn materialized_channel_tasks_preserve_unique_values_under_contention() {
    let channel = bounded(17, Mode::Wait);
    let total = 4096;
    let results = std::thread::scope(|scope| {
        let consumers: Vec<_> = (0..4)
            .map(|_| {
                let reader = channel.reader();
                scope.spawn(move || {
                    let mut values = Vec::new();
                    loop {
                        match wait(reader.read_task().observe()) {
                            Ok(value) => values.push(*value),
                            Err(TaskError::Fault(_)) => return values,
                            Err(other) => panic!("unexpected failure: {other}"),
                        }
                    }
                })
            })
            .collect();
        let producers: Vec<_> = (0..4)
            .map(|lane| {
                let writer = channel.writer();
                scope.spawn(move || {
                    for value in (lane..total).step_by(4) {
                        wait(writer.write_task(value).observe()).unwrap();
                    }
                })
            })
            .collect();
        for producer in producers {
            producer.join().unwrap();
        }
        channel.writer().complete();
        consumers
            .into_iter()
            .flat_map(|consumer| consumer.join().unwrap())
            .collect::<Vec<_>>()
    });
    let mut results = results;
    results.sort_unstable();
    assert_eq!(results, (0..total).collect::<Vec<_>>());
    assert!(channel.reader().completion().is_completed_successfully());
}

#[test]
fn task_registration_racing_close_and_read_settles_at_most_once() {
    for _ in 0..256 {
        let channel = bounded(1, Mode::Wait);
        channel.writer().try_write(5).unwrap();
        let (send, first) = std::thread::scope(|scope| {
            let writer = channel.writer();
            let reader = channel.reader();
            let start = Arc::new(std::sync::Barrier::new(2));
            let started = Arc::clone(&start);
            let writing = scope.spawn(move || {
                started.wait();
                writer.write_task(6)
            });
            start.wait();
            let first = reader.try_read();
            channel.writer().complete();
            (writing.join().unwrap(), first)
        });
        assert_eq!(first, Some(5));
        match wait(send.observe()) {
            Ok(_) => assert_eq!(channel.reader().try_read(), Some(6)),
            Err(TaskError::Fault(_)) => assert_eq!(channel.reader().try_read(), None),
            Err(other) => panic!("unexpected terminal state: {other}"),
        }
        assert_eq!(channel.reader().try_read(), None);
        assert!(channel.reader().completion().is_completed_successfully());
    }
}

#[test]
fn cancelled_channel_iteration_does_not_consume_or_retain_an_item() {
    let channel = Channel::<i32>::unbounded();
    let reader = channel.reader();
    let writer = channel.writer();
    let source = CancellationSource::new();
    let token = source.token();
    let mut next = pin!(reader.read_next_cancellable(&token));
    assert!(
        next.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    source.cancel();
    writer.try_write(23).unwrap();
    assert_eq!(wait(next), Err(TaskError::Cancelled));
    assert_eq!(reader.try_read(), Some(23));
    writer.complete();
    assert_eq!(
        wait(reader.read_next_cancellable(&token)),
        Err(TaskError::Cancelled)
    );
    assert_eq!(
        wait(reader.read_next_cancellable(&CancellationToken::none())),
        Ok(None)
    );
}

#[test]
fn eager_cancellable_channel_operations_unlink_without_losing_items() {
    let channel = bounded(1, Mode::Wait);
    let reader = channel.reader();
    let writer = channel.writer();
    let cancelled = CancellationSource::new();
    cancelled.cancel();
    writer.try_write(7).unwrap();
    assert!(
        reader
            .read_task_cancellable(&cancelled.token())
            .is_cancelled()
    );
    assert!(
        reader
            .wait_to_read_task_cancellable(&cancelled.token())
            .is_cancelled()
    );
    assert_eq!(reader.try_read(), Some(7));
    let source = CancellationSource::new();
    let first = reader.read_task();
    let middle = reader.read_task_cancellable(&source.token());
    let last = reader.read_task_cancellable(&CancellationToken::none());
    let ready = reader.wait_to_read_task_cancellable(&source.token());
    assert!(!middle.is_completed() && !ready.is_completed());
    source.cancel();
    assert!(middle.is_cancelled() && ready.is_cancelled());
    writer.try_write(11).unwrap();
    writer.try_write(13).unwrap();
    assert_eq!(*wait(first.observe()).unwrap(), 11);
    assert_eq!(*wait(last.observe()).unwrap(), 13);
    assert_eq!(reader.count(), 0);

    let source = CancellationSource::new();
    let read = reader.read_task_cancellable(&source.token());
    let ready = reader.wait_to_read_task_cancellable(&source.token());
    // Writer-selected task is already committed before cancellation.
    writer.try_write(17).unwrap();
    source.cancel();
    assert_eq!(*wait(read.observe()).unwrap(), 17);
    assert_eq!(*wait(read.observe()).unwrap(), 17);
    assert!(*wait(ready.observe()).unwrap());
    assert_eq!(reader.try_read(), None);

    let source = CancellationSource::new();
    let read = reader.read_task_cancellable(&source.token());
    let ready = reader.wait_to_read_task_cancellable(&source.token());
    writer.complete();
    assert!(read.is_faulted());
    assert!(!*wait(ready.observe()).unwrap());
    source.cancel();
    assert!(read.is_faulted() && ready.is_completed_successfully());
    assert!(reader.read_task_cancellable(&source.token()).is_cancelled());
}

#[test]
fn eager_receive_delivery_and_cancellation_have_one_winner() {
    for value in 0..128 {
        let channel = Channel::unbounded();
        let source = CancellationSource::new();
        let token = source.token();
        let task = channel.reader().read_task_cancellable(&token);
        let ready = channel.reader().wait_to_read_task_cancellable(&token);
        thread::scope(|s| {
            let writer = channel.writer();
            s.spawn(move || writer.try_write(value).unwrap());
            s.spawn(|| source.cancel());
        });
        match wait(task.observe()) {
            Ok(actual) => {
                assert_eq!(*actual, value);
                assert_eq!(channel.reader().try_read(), None);
            }
            Err(TaskError::Cancelled) => assert_eq!(channel.reader().try_read(), Some(value)),
            Err(other) => panic!("{other:?}"),
        }
        let outcome = wait(ready.observe());
        assert!(outcome.is_ok_and(|ready| *ready) || ready.is_cancelled());
    }
}

#[test]
fn eager_cancellable_writes_preserve_fifo_and_commit_only_once() {
    let channel = bounded(1, Mode::Wait);
    let reader = channel.reader();
    let writer = channel.writer();
    let cancelled = CancellationSource::new();
    cancelled.cancel();
    assert!(
        writer
            .write_task_cancellable(0, &cancelled.token())
            .is_cancelled()
    );
    assert_eq!(reader.try_read(), None);
    writer.try_write(1).unwrap();
    let first = writer.write_task(2);
    let source = CancellationSource::new();
    let middle = writer.write_task_cancellable(3, &source.token());
    let last = writer.write_task_cancellable(4, &CancellationToken::none());
    assert!(!middle.is_completed());
    source.cancel();
    assert!(middle.is_cancelled());
    assert_eq!(reader.try_read(), Some(1));
    assert!(first.is_completed_successfully());
    assert_eq!(reader.try_read(), Some(2));
    assert!(last.is_completed_successfully());
    assert_eq!(reader.try_read(), Some(4));
    assert_eq!(reader.try_read(), None);

    let source = CancellationSource::new();
    writer.try_write(5).unwrap();
    let committed = writer.write_task_cancellable(6, &source.token());
    assert_eq!(reader.try_read(), Some(5));
    source.cancel();
    assert!(committed.is_completed_successfully());
    assert!(wait(committed.observe()).is_ok());
    assert!(wait(committed.observe()).is_ok());
    assert_eq!(reader.try_read(), Some(6));

    writer.try_write(7).unwrap();
    let source = CancellationSource::new();
    let closed = writer.write_task_cancellable(8, &source.token());
    writer.complete();
    assert!(closed.is_faulted());
    source.cancel();
    assert!(closed.is_faulted());
    assert_eq!(reader.try_read(), Some(7));
    assert_eq!(reader.try_read(), None);
}

#[test]
fn cancelled_writes_do_not_trigger_full_mode_eviction() {
    for mode in [
        Mode::Wait,
        Mode::DropWrite,
        Mode::DropNewest,
        Mode::DropOldest,
    ] {
        let channel = bounded(2, mode);
        let source = CancellationSource::new();
        channel.writer().try_write(1).unwrap();
        channel.writer().try_write(2).unwrap();
        source.cancel();
        assert!(
            channel
                .writer()
                .write_task_cancellable(3, &source.token())
                .is_cancelled()
        );
        assert_eq!(channel.reader().try_read(), Some(1));
        assert_eq!(channel.reader().try_read(), Some(2));
    }
}

#[test]
fn committed_full_mode_writes_survive_later_cancellation() {
    for (mode, expected) in [
        (Mode::DropWrite, [1, 2]),
        (Mode::DropNewest, [1, 3]),
        (Mode::DropOldest, [2, 3]),
    ] {
        let channel = bounded(2, mode);
        let source = CancellationSource::new();
        channel.writer().try_write(1).unwrap();
        channel.writer().try_write(2).unwrap();
        let task = channel.writer().write_task_cancellable(3, &source.token());
        source.cancel();
        assert!(task.is_completed_successfully());
        assert_eq!(channel.reader().try_read(), Some(expected[0]));
        assert_eq!(channel.reader().try_read(), Some(expected[1]));
        assert_eq!(channel.reader().try_read(), None);
    }
}

#[test]
fn eager_write_admission_and_cancellation_have_one_winner() {
    for value in 0..128 {
        let channel = bounded(1, Mode::Wait);
        channel.writer().try_write(-1).unwrap();
        let source = CancellationSource::new();
        let task = channel
            .writer()
            .write_task_cancellable(value, &source.token());
        thread::scope(|s| {
            let reader = channel.reader();
            s.spawn(move || assert_eq!(reader.try_read(), Some(-1)));
            s.spawn(|| source.cancel());
        });
        match wait(task.observe()) {
            Ok(_) => assert_eq!(channel.reader().try_read(), Some(value)),
            Err(TaskError::Cancelled) => assert_eq!(channel.reader().try_read(), None),
            Err(other) => panic!("{other:?}"),
        }
        assert_eq!(channel.reader().try_read(), None);
    }
}

#[test]
fn cancelled_queued_payload_drops_once_outside_the_admission_gate() {
    struct Payload(Option<Box<dyn FnOnce() + Send + Sync>>);
    impl Drop for Payload {
        fn drop(&mut self) {
            if let Some(action) = self.0.take() {
                action();
            }
        }
    }
    let channel = bounded(1, Mode::Wait);
    let writer = channel.writer();
    let reader = channel.reader();
    assert!(writer.try_write(Payload(None)).is_ok());
    let drops = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let source = CancellationSource::new();
    let payload = {
        let reader = reader.clone();
        let drops = drops.clone();
        Payload(Some(Box::new(move || {
            assert_eq!(reader.count(), 1);
            drops.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })))
    };
    let task = writer.write_task_cancellable(payload, &source.token());
    source.cancel();
    assert!(task.is_cancelled());
    assert_eq!(drops.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(reader.try_read().is_some());
    assert!(reader.try_read().is_none());
}

struct PanickingChannelWake(&'static str);

impl Wake for PanickingChannelWake {
    fn wake(self: Arc<Self>) {
        panic!("{}", self.0);
    }
}

#[test]
fn direct_delivery_keeps_all_readiness_observers_after_a_reader_wake_panics() {
    let channel = Channel::unbounded();
    let reader = channel.reader();
    let writer = channel.writer();
    let delivered = reader.read_task();
    let ready1 = reader.wait_to_read_task();
    let ready2 = reader.wait_to_read_task();
    let mut observe = pin!(delivered.observe());
    let waker = Waker::from(Arc::new(PanickingChannelWake("reader wake")));
    assert!(
        observe
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| writer.try_write(27)));
    assert!(result.is_err());
    assert_eq!(*delivered.result().unwrap().unwrap(), 27);
    assert!(*ready1.result().unwrap().unwrap());
    assert!(*ready2.result().unwrap().unwrap());
    assert_eq!(reader.count(), 0);
    writer.try_write(28).unwrap();
    assert_eq!(reader.try_read(), Some(28));
}

#[test]
fn closure_settles_all_readers_readiness_and_completion_after_wake_panic() {
    let channel = Channel::<i32>::unbounded();
    let reader = channel.reader();
    let writer = channel.writer();
    let first = reader.read_task();
    let second = reader.read_task();
    let ready = reader.wait_to_read_task();
    let completion = reader.completion();
    let mut observe = pin!(first.observe());
    let waker = Waker::from(Arc::new(PanickingChannelWake("closed reader wake")));
    assert!(
        observe
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| writer.complete())).is_err());
    let error = TaskError::fault("the channel is completed and read");
    assert_eq!(first.result().unwrap(), Err(error.clone()));
    assert_eq!(second.result().unwrap(), Err(error));
    assert!(!*ready.result().unwrap().unwrap());
    assert!(completion.is_completed_successfully());
    assert!(!writer.complete());
}

#[test]
fn closure_settles_every_blocked_write_even_when_its_rejected_value_panics_on_drop() {
    #[derive(Debug)]
    struct Item(bool);
    impl Drop for Item {
        fn drop(&mut self) {
            assert!(!self.0, "discarded pending write");
        }
    }
    let channel = bounded(1, Mode::Wait);
    let reader = channel.reader();
    let writer = channel.writer();
    writer.try_write(Item(false)).unwrap();
    let first = writer.write_task(Item(true));
    let second = writer.write_task(Item(false));
    let completion = reader.completion();
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| writer.complete())).is_err());
    let error = TaskError::fault("the channel is completed");
    assert_eq!(first.result().unwrap(), Err(error.clone()));
    assert_eq!(second.result().unwrap(), Err(error));
    assert!(!completion.is_completed());
    assert!(reader.try_read().is_some());
    assert!(completion.is_completed_successfully());
}

#[test]
fn cancelling_a_pending_write_settles_it_even_if_its_value_panics_on_drop() {
    #[derive(Debug)]
    struct Item(bool);
    impl Drop for Item {
        fn drop(&mut self) {
            assert!(!self.0, "cancelled pending value");
        }
    }
    let channel = bounded(1, Mode::Wait);
    let reader = channel.reader();
    let writer = channel.writer();
    let source = CancellationSource::new();
    writer.try_write(Item(false)).unwrap();
    let cancelled = writer.write_task_cancellable(Item(true), &source.token());
    let next = writer.write_task(Item(false));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| source.cancel())).is_err());
    assert_eq!(cancelled.result().unwrap(), Err(TaskError::Cancelled));
    assert!(!next.is_completed());
    assert!(reader.try_read().is_some());
    assert!(next.is_completed_successfully());
    assert!(reader.try_read().is_some());
}
