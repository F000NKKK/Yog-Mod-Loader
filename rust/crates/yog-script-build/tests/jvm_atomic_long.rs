//! Exact non-null i64 atomics keep the existing generic JVM API.
mod support;

#[test]
fn primitive_long_atomic_preserves_the_generic_surface_and_rmw_semantics() {
    let Some(result) = support::run(
        &[(
            "AtomicLongProbe.ys",
            include_str!("fixtures/AtomicLongProbe.ys"),
        )],
        include_str!("fixtures/atomic-long-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
