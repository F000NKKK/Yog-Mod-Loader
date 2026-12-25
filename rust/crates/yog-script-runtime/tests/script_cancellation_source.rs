use std::{
    future::Future,
    num::NonZeroUsize,
    pin::pin,
    task::{Context, Waker},
    thread,
    time::{Duration, Instant},
};
use yog_script_runtime::{
    CancellationSource, DriverPlan, Scheduler, SchedulerPlan, ScriptCancellationSource, Task,
    TaskError, TimeSpan,
};

const LONG: TimeSpan = TimeSpan::from_ticks(600_000_000);
const DISARM: TimeSpan = TimeSpan::from_ticks(-10_000);

fn scheduler(drivers: DriverPlan) -> Scheduler {
    Scheduler::from_plan(SchedulerPlan::new(NonZeroUsize::new(2).unwrap(), drivers)).unwrap()
}

fn eventually(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !condition() {
        assert!(Instant::now() < end, "cancellation state did not settle");
        thread::sleep(Duration::from_millis(1));
    }
}

fn metrics(runtime: &Scheduler) -> usize {
    runtime.with_context(|| {
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks()
    })
}

#[test]
fn disposal_leaves_existing_tokens_pending_without_abandonment() {
    let token = {
        let source = ScriptCancellationSource::new();
        let token = source.token();
        source.dispose();
        source.dispose();
        assert!(source.cancel().is_err());
        assert!(source.cancel_after(DISARM).is_err());
        assert!(!source.is_cancelled());
        token
    };
    assert!(token.can_be_cancelled());
    assert!(!token.is_cancelled());
    let mut observer = pin!(token.cancelled());
    assert!(
        observer
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    // Existing native host ownership deliberately still cancels on drop.
    let native = CancellationSource::new();
    let token = native.token();
    drop(native);
    assert!(token.is_cancelled());
}

#[test]
fn disposal_disarms_owned_deadline_without_cancelling_a_detached_child() {
    let runtime = scheduler(DriverPlan::Timers);
    let initial = metrics(&runtime);
    let source = ScriptCancellationSource::new();
    let token = source.token();
    let child = runtime.with_context(|| {
        source.cancel_after(LONG).unwrap();
        Task::start_cancellable_delay(Duration::from_secs(60), &token)
    });
    assert_eq!(metrics(&runtime), initial + 2);
    drop(source);
    eventually(|| metrics(&runtime) == initial + 1);
    assert!(!token.is_cancelled() && !child.is_completed());
    runtime.shutdown(Duration::from_secs(1));
    assert_eq!(child.result().unwrap(), Err(TaskError::Cancelled));
    assert!(!token.is_cancelled());
}

#[test]
fn replacement_validation_and_disarm_preserve_the_old_deadline() {
    let runtime = scheduler(DriverPlan::Timers);
    let source = ScriptCancellationSource::new();
    runtime.with_context(|| source.cancel_after(LONG)).unwrap();
    for invalid in [-1, i64::MIN, i64::MAX] {
        assert!(source.cancel_after(TimeSpan::from_ticks(invalid)).is_err());
    }
    assert!(source.cancel_after(TimeSpan::from_ticks(20_000)).is_err());
    let compute = scheduler(DriverPlan::Compute);
    assert!(
        compute
            .with_context(|| source.cancel_after(TimeSpan::from_ticks(20_000)))
            .is_err()
    );
    assert_eq!(metrics(&runtime), 1);
    source.cancel_after(DISARM).unwrap();
    eventually(|| metrics(&runtime) == 0);
    assert!(!source.is_cancelled());
    runtime
        .with_context(|| source.cancel_after(TimeSpan::from_ticks(20_000)))
        .unwrap();
    eventually(|| source.is_cancelled());
    source.cancel().unwrap();
    assert!(source.cancel_after(TimeSpan::from_ticks(-1)).is_err());
    source.cancel_after(LONG).unwrap(); // Already cancelled, no entered scheduler.
    source.dispose();
    assert!(source.token().is_cancelled()); // Disposal never rolls cancellation back.
}

#[test]
fn many_sources_share_the_existing_worker_pool_and_revoke_on_scope_end() {
    let runtime = scheduler(DriverPlan::Timers);
    let baseline = metrics(&runtime);
    let sources = (0..256)
        .map(|_| {
            let source = ScriptCancellationSource::new();
            runtime.with_context(|| source.cancel_after(LONG)).unwrap();
            source
        })
        .collect::<Vec<_>>();
    let tokens = sources
        .iter()
        .map(ScriptCancellationSource::token)
        .collect::<Vec<_>>();
    assert_eq!(metrics(&runtime), baseline + 256);
    drop(sources);
    eventually(|| metrics(&runtime) == baseline);
    assert!(tokens.iter().all(|token| !token.is_cancelled()));
}

#[test]
fn concurrent_disposal_and_replacement_leave_no_late_deadline() {
    let runtime = scheduler(DriverPlan::Timers);
    let baseline = metrics(&runtime);
    for _ in 0..128 {
        let source = ScriptCancellationSource::new();
        let token = source.token();
        runtime.with_context(|| source.cancel_after(LONG)).unwrap();
        thread::scope(|scope| {
            let replace = scope.spawn(|| runtime.with_context(|| source.cancel_after(LONG)));
            scope.spawn(|| source.dispose());
            let _ = replace.join().unwrap(); // Success (before disposal) or disposed fault.
        });
        drop(source);
        assert!(!token.is_cancelled());
    }
    eventually(|| metrics(&runtime) == baseline);
}

#[test]
fn linked_sources_are_eager_detachable_and_need_no_scheduler() {
    let a = ScriptCancellationSource::new();
    let b = ScriptCancellationSource::new();
    let linked = ScriptCancellationSource::linked(&a.token(), &b.token());
    let nested = ScriptCancellationSource::linked(&linked.token(), &a.token());
    assert!(!linked.is_cancelled() && !nested.is_cancelled());
    let token = linked.token();
    b.cancel().unwrap();
    // Synchronous publication without a scheduler or observer polling.
    assert!(token.is_cancelled() && nested.is_cancelled());
    assert!(!a.is_cancelled());

    let detached = ScriptCancellationSource::linked(&a.token(), &a.token());
    let token = detached.token();
    detached.dispose();
    drop(detached);
    a.cancel().unwrap();
    assert!(!token.is_cancelled());

    let late = ScriptCancellationSource::linked(&a.token(), &b.token());
    assert!(late.is_cancelled());
    late.dispose();
    assert!(late.is_cancelled());
}

#[test]
fn linked_sources_unregister_on_manual_cancel_deadline_and_dispose() {
    let runtime = scheduler(DriverPlan::Timers);
    let parent = ScriptCancellationSource::new();
    let sources = (0..256)
        .map(|_| ScriptCancellationSource::linked(&parent.token(), &parent.token()))
        .collect::<Vec<_>>();
    assert_eq!(metrics(&runtime), 0);
    for source in &sources[..128] {
        source.cancel().unwrap();
    }
    for source in &sources[128..192] {
        runtime
            .with_context(|| source.cancel_after(TimeSpan::from_ticks(20_000)))
            .unwrap();
    }
    for source in &sources[192..] {
        source.dispose();
    }
    eventually(|| {
        sources[..192]
            .iter()
            .all(ScriptCancellationSource::is_cancelled)
    });
    eventually(|| metrics(&runtime) == 0);
    parent.cancel().unwrap();
    assert!(sources[192..].iter().all(|source| !source.is_cancelled()));
}

#[test]
fn concurrent_parent_cancellation_and_disposal_make_one_final_selection() {
    for _ in 0..256 {
        let parent = ScriptCancellationSource::new();
        let other = ScriptCancellationSource::new();
        let linked = ScriptCancellationSource::linked(&parent.token(), &other.token());
        thread::scope(|scope| {
            scope.spawn(|| parent.cancel().unwrap());
            scope.spawn(|| linked.dispose());
        });
        let token = linked.token();
        let selected = token.is_cancelled();
        other.cancel().unwrap();
        drop(linked);
        assert_eq!(token.is_cancelled(), selected);
    }
}
