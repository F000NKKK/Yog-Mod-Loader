use super::{
    CLOCK, NativeProbe, NativeSource, SETTINGS, lower_project, lower_project_with_runtime, support,
};

const READER: &str = include_str!("../fixtures/native_di/InjectedReader.ys");
const SOURCES: &[NativeSource<'_>] = &[
    NativeSource {
        name: "Clock.ys",
        text: CLOCK,
    },
    NativeSource {
        name: "Settings.ys",
        text: SETTINGS,
    },
    NativeSource {
        name: "InjectedReader.ys",
        text: READER,
    },
];

#[test]
fn injected_constructor_moves_existing_host_dependencies() {
    assert!(lower_project(SOURCES).is_err());
    let code = lower_project_with_runtime(SOURCES).unwrap().code;
    assert!(code.contains("f__clock: ::yog_di::Arc<YsClock>"), "{code}");
    assert!(code.contains("v_clock: ::yog_di::Arc<YsClock>"), "{code}");
    assert!(code.contains("f__clock: v_clock"), "{code}");
    assert!(!code.contains(".resolve"), "{code}");
    assert!(!code.contains(".clone()"), "{code}");
    let probe = NativeProbe::new(
        &code,
        include_str!("../fixtures/native_di/injected-driver.rs.txt"),
        "injected",
    );
    for flags in [&[][..], &["--release"][..]] {
        assert_eq!(probe.run(flags).trim(), "PASS");
    }
}

#[test]
fn injected_constructor_matches_real_jvm() {
    let Some(result) = support::run(
        &[
            ("Clock.ys", CLOCK),
            ("Settings.ys", SETTINGS),
            ("InjectedReader.ys", READER),
        ],
        include_str!("../fixtures/native_di/injected-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn invalid_shared_field_construction_is_rejected() {
    for source in [
        READER.replace("private readonly Shared<Clock>", "private Shared<Clock>"),
        READER.replace("_clock = move clock", "_clock = clock"),
        READER.replace(
            "Shared<Clock> clock, Shared<i32>",
            "in Shared<Clock> clock, Shared<i32>",
        ),
        READER.replace("_clock = move clock;", ""),
    ] {
        let sources = [
            SOURCES[0],
            SOURCES[1],
            NativeSource {
                name: "InjectedReader.ys",
                text: &source,
            },
        ];
        assert!(lower_project_with_runtime(&sources).is_err(), "{source}");
    }
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn injected_read_matches_direct_borrow() {
    let code = lower_project_with_runtime(SOURCES).unwrap().code;
    let probe = NativeProbe::new(
        &code,
        include_str!("../fixtures/native_di/injected-benchmark.rs.txt"),
        "injected-benchmark",
    );
    eprintln!("{}", probe.run(&["--release"]));
}

const COMPOSITION: &str = include_str!("../fixtures/native_di/ReaderComposition.ys");

fn composition_sources(source: &str) -> Vec<NativeSource<'_>> {
    let mut sources = SOURCES.to_vec();
    sources.push(NativeSource {
        name: "ReaderComposition.ys",
        text: source,
    });
    sources
}

#[test]
fn authored_composition_transfers_resolved_handles_to_constructor() {
    let sources = composition_sources(COMPOSITION);
    assert!(lower_project(&sources).is_err());
    let code = lower_project_with_runtime(&sources)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(
        code.contains("YsInjectedReader::new(v_clock, v_offset, v_settings)"),
        "{code}"
    );
    assert!(!code.contains(".clone()"), "{code}");
    let probe = NativeProbe::new(
        &code,
        include_str!("../fixtures/native_di/composition-driver.rs.txt"),
        "composition",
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
            ("Settings.ys", SETTINGS),
            ("InjectedReader.ys", READER),
            ("ReaderComposition.ys", COMPOSITION),
        ],
        include_str!("../fixtures/native_di/composition-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn composition_rejects_non_owned_or_implicit_transfers() {
    for source in [
        COMPOSITION.replace("move clock", "clock"),
        COMPOSITION
            .replace("let clock = scope.Resolve<Clock>();", "")
            .replace("in Scope scope,", "in Scope scope, in Shared<Clock> clock,"),
        COMPOSITION.replace("let clock =", "let mut clock ="),
        COMPOSITION.replace(
            "return reader.Read(delta)",
            "return clock.Value.Ticks + reader.Read(delta)",
        ),
    ] {
        assert!(
            lower_project_with_runtime(&composition_sources(&source)).is_err(),
            "{source}"
        );
    }
}
