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
