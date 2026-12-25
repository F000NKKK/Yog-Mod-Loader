use std::{hint::black_box, time::Instant};

use super::*;

#[test]
#[ignore = "local release-mode microbenchmark"]
fn duplicate_completion_admission_benchmark() {
    let shared = Shared::<i32>::pending();
    assert!(shared.complete_value(0));
    const CALLS: usize = 1 << 20;
    let sample = |old: bool| {
        let start = Instant::now();
        for value in 0..CALLS {
            let item = black_box(value as i32);
            let accepted = if old {
                shared.complete(Ok(Arc::new(item)))
            } else {
                shared.complete_value(item)
            };
            assert!(!black_box(accepted));
        }
        start.elapsed().as_secs_f64() * 1e9 / CALLS as f64
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    for _ in 0..9 {
        before.push(sample(true));
        after.push(sample(false));
        after.push(sample(false));
        before.push(sample(true));
    }
    before.sort_by(f64::total_cmp);
    after.sort_by(f64::total_cmp);
    eprintln!(
        "duplicate scalar completion, ns/op: old p50 {:.3}; new p50 {:.3}; samples {before:?} {after:?}",
        before[9], after[9]
    );
}
