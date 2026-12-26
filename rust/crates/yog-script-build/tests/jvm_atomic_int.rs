//! Exact non-null i32 atomics keep the existing generic JVM API.
mod support;

#[test]
fn primitive_int_atomic_preserves_the_generic_surface_and_rmw_semantics() {
    let Some(result) = support::run(
        &[(
            "AtomicIntProbe.ys",
            include_str!("fixtures/AtomicIntProbe.ys"),
        )],
        include_str!("fixtures/atomic-int-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
