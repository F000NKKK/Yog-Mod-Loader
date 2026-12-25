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
