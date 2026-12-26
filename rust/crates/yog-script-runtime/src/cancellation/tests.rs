use super::*;

#[test]
fn linked_source_releases_every_parent_observer() {
    let parent = ScriptCancellationSource::new();
    let other = ScriptCancellationSource::new();
    let a = parent.token();
    let b = other.token();
    let first = &a.signals()[0];
    let second = &b.signals()[0];

    for _ in 0..256 {
        let linked = ScriptCancellationSource::linked(&a, &a);
        assert_eq!(first.observer_count(), 1);
        drop(linked);
        assert_eq!(first.observer_count(), 0);

        let linked = ScriptCancellationSource::linked(&a, &b);
        assert_eq!(first.observer_count(), 1);
        assert_eq!(second.observer_count(), 1);
        linked.cancel().unwrap();
        assert_eq!(first.observer_count(), 0);
        assert_eq!(second.observer_count(), 0);
    }

    let linked = ScriptCancellationSource::linked(&a, &b);
    parent.cancel().unwrap();
    assert!(linked.is_cancelled());
    assert_eq!(second.observer_count(), 0);
}

#[test]
fn materialized_timers_release_subscriptions_on_all_terminal_paths() {
    use crate::{DriverPlan, SchedulerPlan, TaskStatus};
    use std::{
        num::NonZeroUsize,
        thread,
        time::{Duration, Instant},
    };

    let scheduler = Scheduler::from_plan(SchedulerPlan::new(
        NonZeroUsize::new(2).unwrap(),
        DriverPlan::Timers,
    ))
    .unwrap();
    let a = CancellationSource::new();
    let b = CancellationSource::new();
    let linked = CancellationSource::linked(&[a.token(), b.token()]);
    let token = linked.token();
    let observed = || {
        token
            .signals()
            .iter()
            .map(Task::observer_count)
            .sum::<usize>()
    };
    let task =
        scheduler.with_context(|| Task::start_cancellable_delay(Duration::from_secs(60), &token));
    assert_eq!(observed(), 3);
    b.cancel();
    assert_eq!(task.status(), TaskStatus::Cancelled);
    assert_eq!(observed(), 0);

    let independent = ScriptCancellationSource::new();
    let token = independent.token();
    let signal = &token.signals()[0];
    let expired =
        scheduler.with_context(|| Task::start_cancellable_delay(Duration::from_millis(5), &token));
    independent.dispose();
    assert!(!token.is_cancelled());
    let deadline = Instant::now() + Duration::from_secs(8);
    while !expired.is_completed() || signal.observer_count() != 0 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(expired.status(), TaskStatus::Succeeded);
    let pending =
        scheduler.with_context(|| Task::start_cancellable_delay(Duration::from_secs(60), &token));
    assert_eq!(signal.observer_count(), 1);
    scheduler.shutdown(Duration::from_secs(1));
    assert_eq!(pending.status(), TaskStatus::Cancelled);
    assert_eq!(signal.observer_count(), 0);
    assert!(!token.is_cancelled());
}
