use super::{
    CLOCK, NativeProbe, NativeSource, PRIMARY, lower_project, lower_project_with_runtime, support,
};

const COMPOSITION: &str = include_str!("../fixtures/native_di/HostComposition.ys");
const SOURCES: &[NativeSource<'_>] = &[
    NativeSource {
        name: "Clock.ys",
        text: CLOCK,
    },
    NativeSource {
        name: "Primary.ys",
        text: PRIMARY,
    },
    NativeSource {
        name: "HostComposition.ys",
        text: COMPOSITION,
    },
];

#[test]
fn authored_composition_registers_in_the_host_builder() {
    assert!(lower_project(SOURCES).unwrap().requires_di());
    let code = lower_project_with_runtime(SOURCES)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("register::<YsClock, _, _>"), "{code}");
    assert!(
        code.contains("register_keyed::<YsClock, YsPrimary, _, _>"),
        "{code}"
    );
    let probe = NativeProbe::new(
        &code,
        include_str!("../fixtures/native_di/builder-driver.rs.txt"),
        "builder",
    );
    for flags in [&[][..], &["--release"][..]] {
        assert_eq!(probe.run(flags).trim(), "PASS");
    }
}

#[test]
fn authored_composition_matches_real_jvm() {
    let Some(result) = support::run(
        &[
            ("Clock.ys", CLOCK),
            ("Primary.ys", PRIMARY),
            ("HostComposition.ys", COMPOSITION),
        ],
        include_str!("../fixtures/native_di/builder-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn native_composition_rejects_builder_escape_and_nonfactory_operations() {
    for source in [
        COMPOSITION.replace("ref ContainerBuilder", "in ContainerBuilder"),
        COMPOSITION.replace(
            "builder.Register<i32>(Lifetime.Transient, () => new Shared<i32>(17));",
            "builder.Build();",
        ),
        COMPOSITION.replace(
            "builder.Register<i32>(Lifetime.Transient, () => new Shared<i32>(17));",
            "let copy = builder;",
        ),
    ] {
        let sources = [
            SOURCES[0],
            SOURCES[1],
            NativeSource {
                name: "HostComposition.ys",
                text: &source,
            },
        ];
        assert!(lower_project_with_runtime(&sources).is_err(), "{source}");
    }
}

const DEPENDENT_READER: &str = include_str!("../fixtures/native_di/DependentReader.ys");
const DEPENDENT_COMPOSITION: &str = include_str!("../fixtures/native_di/DependentComposition.ys");
const DEPENDENT_SOURCES: &[NativeSource<'_>] = &[
    SOURCES[0],
    SOURCES[1],
    NativeSource {
        name: "DependentReader.ys",
        text: DEPENDENT_READER,
    },
    NativeSource {
        name: "DependentComposition.ys",
        text: DEPENDENT_COMPOSITION,
    },
];

#[test]
fn authored_typed_dependency_factories_use_the_host_graph() {
    let code = lower_project_with_runtime(DEPENDENT_SOURCES)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("::yog_di::dependency::<YsClock>()"), "{code}");
    assert!(
        code.contains("::yog_di::keyed_dependency::<YsClock, YsPrimary>()"),
        "{code}"
    );
    let probe = NativeProbe::new(
        &code,
        include_str!("../fixtures/native_di/dependency-builder-driver.rs.txt"),
        "dependency-builder",
    );
    for flags in [&[][..], &["--release"][..]] {
        assert_eq!(probe.run(flags).trim(), "PASS");
    }
}

#[test]
fn authored_typed_dependency_factories_match_real_jvm() {
    let sources = DEPENDENT_SOURCES
        .iter()
        .map(|source| (source.name, source.text))
        .collect::<Vec<_>>();
    let Some(result) = support::run(
        &sources,
        include_str!("../fixtures/native_di/dependency-builder-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn authored_dependency_factories_reject_an_unchecked_descriptor() {
    for source in [
        DEPENDENT_COMPOSITION.replace("Dependencies.Of<Clock>()", "Dependencies.Of<i32>()"),
        DEPENDENT_COMPOSITION.replace("Dependencies.Of<Clock>()", "DependencyProvider.Get()"),
        DEPENDENT_COMPOSITION.replace("move clock", "clock"),
    ] {
        let sources = [
            DEPENDENT_SOURCES[0],
            DEPENDENT_SOURCES[1],
            DEPENDENT_SOURCES[2],
            NativeSource {
                name: "DependentComposition.ys",
                text: &source,
            },
        ];
        assert!(lower_project_with_runtime(&sources).is_err(), "{source}");
    }
}

const PAIR_READER: &str = include_str!("../fixtures/native_di/PairReader.ys");
const PAIR_COMPOSITION: &str = include_str!("../fixtures/native_di/PairComposition.ys");
const PAIR_SOURCES: &[NativeSource<'_>] = &[
    SOURCES[0],
    SOURCES[1],
    NativeSource {
        name: "PairReader.ys",
        text: PAIR_READER,
    },
    NativeSource {
        name: "PairComposition.ys",
        text: PAIR_COMPOSITION,
    },
];

#[test]
fn nested_dependency_pairs_use_the_host_graph() {
    let code = lower_project_with_runtime(PAIR_SOURCES)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("::yog_di::dependency::<YsClock>()"), "{code}");
    assert!(
        code.contains("::yog_di::keyed_dependency::<YsClock, YsPrimary>()"),
        "{code}"
    );
    let probe = NativeProbe::new(
        &code,
        include_str!("../fixtures/native_di/pair-builder-driver.rs.txt"),
        "pair-builder",
    );
    for flags in [&[][..], &["--release"][..]] {
        assert_eq!(probe.run(flags).trim(), "PASS");
    }
}

#[test]
fn nested_dependency_pairs_match_real_jvm() {
    let sources = PAIR_SOURCES
        .iter()
        .map(|source| (source.name, source.text))
        .collect::<Vec<_>>();
    let Some(result) = support::run(
        &sources,
        include_str!("../fixtures/native_di/pair-builder-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nested_dependency_pairs_reject_inexact_descriptors_and_borrowed_transfers() {
    for source in [
        PAIR_COMPOSITION.replace(
            "Dependencies.Keyed<Clock, Primary>()",
            "Dependencies.Of<i32>()",
        ),
        PAIR_COMPOSITION.replace("move values.Item1", "values.Item1"),
        PAIR_COMPOSITION.replace("move values.Item2.Item1", "move values.Item2.Item2"),
        PAIR_COMPOSITION.replace("Dependencies.Pair(", "OtherDependencies.Pair("),
    ] {
        let sources = [
            PAIR_SOURCES[0],
            PAIR_SOURCES[1],
            PAIR_SOURCES[2],
            NativeSource {
                name: "PairComposition.ys",
                text: &source,
            },
        ];
        assert!(lower_project_with_runtime(&sources).is_err(), "{source}");
    }
}
