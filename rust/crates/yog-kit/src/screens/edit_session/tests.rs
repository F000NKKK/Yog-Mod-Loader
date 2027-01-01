use super::*;

#[derive(Debug, PartialEq, Eq)]
struct Target(String);

#[test]
fn deferred_open_coalesces_without_requiring_clone_or_default() {
    let mut session = EditSession::default();
    assert!(session.request(Target("first".into())));
    assert!(!session.request(Target("second".into())));
    session.end();
    assert_eq!(session.begin(), Some(&Target("second".into())));
    session.end();
    assert!(session.begin().is_none());
}

#[test]
fn validation_and_transport_retry_preserve_the_original_target() {
    let mut session = EditSession::default();
    session.request(21);
    session.begin();
    assert!(session.prepare::<u32>(|_| None).is_none());
    let submission = session.prepare(|target| Some(target * 2)).unwrap();
    assert_eq!(*submission.command(), 42);
    assert!(session.prepare(|target| Some(*target)).is_none());
    assert!(!session.complete(submission, false));
    let retry = session.prepare(|target| Some(target + 1)).unwrap();
    assert_eq!(*retry.command(), 22);
    assert!(session.complete(retry, true));
    assert!(session.prepare(|target| Some(*target)).is_none());
}

#[test]
fn replacement_and_close_revoke_in_flight_submissions() {
    for sent in [true, false] {
        let mut session = EditSession::default();
        session.request(1);
        session.begin();
        let stale = session.prepare(|target| Some(*target)).unwrap();
        session.request(2);
        session.end();
        session.begin();
        let current = session.prepare(|target| Some(*target)).unwrap();
        assert!(!session.complete(stale, sent));
        assert!(session.complete(current, true));

        session.request(3);
        session.begin();
        let cancelled = session.prepare(|target| Some(*target)).unwrap();
        session.end();
        assert!(!session.complete(cancelled, sent));
        assert!(session.prepare(|target| Some(*target)).is_none());
    }
}

#[test]
fn foreign_submissions_cannot_complete_another_session() {
    let mut a = EditSession::default();
    let mut b = EditSession::default();
    a.request(1);
    b.request(2);
    a.begin();
    b.begin();
    let first = a.prepare(|target| Some(*target)).unwrap();
    let second = b.prepare(|target| Some(*target)).unwrap();
    assert!(!b.complete(first, true));
    assert!(b.complete(second, true));
}
