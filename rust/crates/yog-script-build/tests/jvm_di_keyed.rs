//! Real authored qualified registrations on the JVM.
mod support;

const SOURCES: &[(&str, &str)] = &[
    (
        "IQualifiedClock.ys",
        include_str!("fixtures/di_keyed/IQualifiedClock.ys"),
    ),
    (
        "QualifiedClock.ys",
        include_str!("fixtures/di_keyed/QualifiedClock.ys"),
    ),
    (
        "PrimaryKey.ys",
        include_str!("fixtures/di_keyed/PrimaryKey.ys"),
    ),
    (
        "SecondaryKey.ys",
        include_str!("fixtures/di_keyed/SecondaryKey.ys"),
    ),
    (
        "QualifiedKey.ys",
        include_str!("fixtures/di_keyed/QualifiedKey.ys"),
    ),
    (
        "QualifiedConsumer.ys",
        include_str!("fixtures/di_keyed/QualifiedConsumer.ys"),
    ),
    (
        "QualifiedModule.ys",
        include_str!("fixtures/di_keyed/QualifiedModule.ys"),
    ),
    (
        "QualifiedProbe.ys",
        include_str!("fixtures/di_keyed/QualifiedProbe.ys"),
    ),
];

#[test]
fn keyed_lifetimes_async_and_module_atomicity() {
    let Some(result) = support::run(SOURCES, include_str!("fixtures/di_keyed/driver.java.txt"))
    else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn keyed_graph_rejects_missing_cycles_captive_and_duplicates() {
    for (name, expected) in [
        ("Missing", "missing service"),
        ("Cycle", "dependency cycle"),
        ("Captive", "singleton captures scoped dependency"),
        ("Duplicate", "duplicate service"),
    ] {
        let expr = format!(
            "((java.util.function.Supplier<String>) () -> {{ try {{ t.QualifiedProbeScript.QualifiedProbe.{name}(); return \"accepted\"; }} catch (dev.yog.script.YsPanic p) {{ return p.getMessage(); }} }}).get()"
        );
        let Some(result) = support::run(SOURCES, &expr) else {
            return;
        };
        assert!(
            result.starts_with(expected)
                && result.contains(if name == "Captive" {
                    "SecondaryKey"
                } else {
                    "PrimaryKey"
                }),
            "{name}: {result}"
        );
    }
}

#[test]
fn optional_resolution_preserves_lifetimes_and_failures() {
    let mut sources = SOURCES.to_vec();
    sources.push((
        "OptionalProbe.ys",
        include_str!("fixtures/di_keyed/OptionalProbe.ys"),
    ));
    let Some(result) = support::run(
        &sources,
        include_str!("fixtures/di_keyed/optional-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
