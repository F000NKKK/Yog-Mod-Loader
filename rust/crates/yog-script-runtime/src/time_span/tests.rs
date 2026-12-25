use super::*;

#[test]
fn seconds_round_and_validate_like_the_jvm() {
    for (seconds, nanos) in [
        (f64::NAN, 0),
        (f64::NEG_INFINITY, 0),
        (-1.0, 0),
        (-0.0, 0),
        (0.0, 0),
        (0.49e-9, 0),
        (0.5e-9, 1),
        (1.5e-9, 2),
        (1.25, 1_250_000_000),
        (f64::INFINITY, i64::MAX as u64),
    ] {
        assert_eq!(seconds_delay(seconds).as_nanos(), u128::from(nanos));
    }
    assert_eq!(
        cancellable_seconds_delay(0.5e-9).unwrap(),
        Duration::from_nanos(1)
    );
    for seconds in [
        -f64::MIN_POSITIVE,
        -1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e15,
    ] {
        assert!(cancellable_seconds_delay(seconds).is_err());
    }
}

#[test]
fn time_span_cancellable_conversion_is_exact_even_at_i64_boundary() {
    let max = i64::MAX / 100;
    for ticks in [0, 1, 10_000_001, max] {
        let span = TimeSpan::from_ticks(ticks);
        assert_eq!(span.ticks(), ticks);
        assert_eq!(
            span.cancellable_delay().unwrap().as_nanos(),
            u128::try_from(ticks).unwrap() * 100
        );
    }
    for ticks in [-1, i64::MIN, max + 1, i64::MAX] {
        assert!(TimeSpan::from_ticks(ticks).cancellable_delay().is_err());
    }
    assert_eq!(std::mem::size_of::<TimeSpan>(), 8);
}
