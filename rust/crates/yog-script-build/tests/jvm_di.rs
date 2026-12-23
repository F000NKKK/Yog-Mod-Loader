//! The authored dependency-injection library, compiled to Java and run on the JVM.
mod support;

const SOURCE: &[(&str, &str)] = &[(
    "DependencyInjection.ys",
    include_str!("fixtures/DependencyInjection.ys"),
)];

#[test]
fn typed_handles_are_shared_by_their_declared_lifetime() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.Lifetimes()") else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn different_closed_generic_types_have_distinct_registrations() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.ClosedGenerics()")
    else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn typed_dependency_pairs_compose() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.Paired()") else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn separate_builds_never_share_singletons() {
    let Some(output) = support::run(SOURCE, "t.DependencyInjectionScript.Probe.Isolated()") else {
        return;
    };
    assert_eq!(output, "true");
}

#[test]
fn the_graph_rejects_bad_registrations() {
    for (name, expected) in [
        ("Missing", "missing service"),
        ("Duplicate", "duplicate service"),
        ("Cycle", "dependency cycle"),
        ("Captive", "singleton captures scoped dependency"),
        ("Disposed", "scope is disposed"),
    ] {
        let expr = format!(
            "((java.util.function.Supplier<String>) () -> {{ try {{ t.DependencyInjectionScript.Probe.{name}(); return \"accepted\"; }} catch (dev.yog.script.YsPanic p) {{ return p.getMessage(); }} }}).get()"
        );
        let Some(output) = support::run(SOURCE, &expr) else {
            return;
        };
        assert!(output.starts_with(expected), "{name}: {output}");
    }
}
