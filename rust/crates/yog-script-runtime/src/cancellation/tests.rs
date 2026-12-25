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
