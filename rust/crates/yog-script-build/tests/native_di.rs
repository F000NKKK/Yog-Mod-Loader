mod support;

use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project, lower_project_with_runtime};

const CLOCK: &str = include_str!("fixtures/native_di/Clock.ys");
const PRIMARY: &str = include_str!("fixtures/native_di/Primary.ys");
const SETTINGS: &str = include_str!("fixtures/native_di/Settings.ys");
const SERVICES: &str = include_str!("fixtures/native_di/HostServices.ys");
const SOURCES: &[NativeSource<'_>] = &[
    NativeSource {
        name: "Primary.ys",
        text: PRIMARY,
    },
    NativeSource {
        name: "Clock.ys",
        text: CLOCK,
    },
    NativeSource {
        name: "Settings.ys",
        text: SETTINGS,
    },
    NativeSource {
        name: "HostServices.ys",
        text: SERVICES,
    },
];

#[test]
fn native_host_scope_uses_the_existing_rust_graph() {
    lower_project(SOURCES).unwrap_or_else(|e| panic!("{e:#?}"));
    let code = lower_project_with_runtime(SOURCES)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains(".resolve::<YsClock>()"), "{code}");
    assert!(code.contains(".resolve::<i32>()"), "{code}");
    assert!(code.contains(".is_registered::<YsClock>()"), "{code}");
    assert!(
        code.contains(".is_registered_keyed::<YsClock, YsPrimary>()"),
        "{code}"
    );
    assert!(
        code.contains("fn ys_Read(&self, v_scope: &::yog_di::Scope, v_delta: i32)"),
        "{code}"
    );
    assert!(
        code.contains("let v_clock = v_scope.resolve::<YsClock>()"),
        "{code}"
    );
    assert!(code.contains("(&**(v_clock)).ys_Read(v_delta)"), "{code}");
    assert!(
        code.contains("fn ys_ReadShared(&self, v_clock: &::yog_di::Arc<YsClock>, v_delta: i32)"),
        "{code}"
    );
    assert!(
        code.contains(".resolve_keyed::<YsClock, YsPrimary>()"),
        "{code}"
    );
    assert!(code.contains(".try_resolve::<YsClock>()"), "{code}");
    assert!(
        code.contains(".try_resolve_keyed::<YsClock, YsPrimary>()"),
        "{code}"
    );
    assert!(code.contains("Option<::yog_di::Arc<YsClock>>"), "{code}");
    assert!(code.contains("v_clock.as_ref().expect"), "{code}");
    let probe = NativeProbe::new(
        &code,
        include_str!("fixtures/native_di/driver.rs.txt"),
        "contract",
    );
    for flags in [&[][..], &["--release"][..]] {
        assert_eq!(probe.run(flags).trim(), "PASS");
    }
}

struct NativeProbe {
    work: std::path::PathBuf,
}

impl NativeProbe {
    fn new(code: &str, driver: &str, label: &str) -> Self {
        let work =
            std::env::temp_dir().join(format!("yog-native-di-{label}-{}", std::process::id()));
        std::fs::create_dir_all(work.join("src")).unwrap();
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let runtime = crates.join("yog-script-runtime").canonicalize().unwrap();
        let di = crates.join("yog-di").canonicalize().unwrap();
        std::fs::write(work.join("Cargo.toml"), format!("[package]\nname = \"yog-native-di-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[dependencies]\nyog-script-runtime = {{ path = {:?} }}\nyog-di = {{ path = {:?} }}\n",runtime.display().to_string(),di.display().to_string())).unwrap();
        std::fs::copy(crates.join("../Cargo.lock"), work.join("Cargo.lock")).unwrap();
        std::fs::write(work.join("src/main.rs"), format!("{code}\n{driver}")).unwrap();
        Self { work }
    }

    fn run(&self, flags: &[&str]) -> String {
        let run = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&self.work)
            .env("CARGO_TARGET_DIR", self.work.join("target"))
            .env("RUSTFLAGS", "-D warnings")
            .args(["run", "--offline", "--quiet"])
            .args(flags)
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        String::from_utf8(run.stdout).unwrap()
    }
}

impl Drop for NativeProbe {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.work);
        }
    }
}

#[test]
#[ignore = "local release-mode microbenchmark"]
fn shared_di_generated_lookup_benchmark() {
    let code = lower_project_with_runtime(SOURCES).unwrap().code;
    let probe = NativeProbe::new(
        &code,
        include_str!("fixtures/native_di/benchmark.rs.txt"),
        "bench",
    );
    eprintln!("{}", probe.run(&["--release"]));
}

#[test]
fn same_host_scope_source_matches_real_jvm() {
    let Some(result) = support::run(
        &[
            ("Clock.ys", CLOCK),
            ("HostServices.ys", SERVICES),
            ("Primary.ys", PRIMARY),
            ("Settings.ys", SETTINGS),
        ],
        include_str!("fixtures/native_di/driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn authored_scope_name_is_not_mistaken_for_the_system_di_scope() {
    let own_scope = "public sealed class Scope { public readonly i32 Value => 7; }";
    let consumer =
        "public sealed class Consumer { public static i32 Read(in Scope scope) => scope.Value; }";
    let code = lower_project_with_runtime(&[
        NativeSource {
            name: "Scope.ys",
            text: own_scope,
        },
        NativeSource {
            name: "Consumer.ys",
            text: consumer,
        },
    ])
    .unwrap()
    .code;
    assert!(code.contains("&YsScope"), "{code}");
    assert!(!code.contains("::yog_di::"), "{code}");
}

#[test]
fn unsupported_scope_escape_is_rejected_by_native_lowering() {
    let source = "using System.DependencyInjection; public sealed class Unsupported { public static Scope Escape(in Scope scope) => scope; }";
    assert!(
        lower_project_with_runtime(&[NativeSource {
            name: "Unsupported.ys",
            text: source
        }])
        .is_err()
    );
}

#[test]
fn shared_service_consumer_rejects_mutation_aliasing_and_unowned_objects() {
    let service = r#"public sealed class MutableService {
        private i32 _count = 0;
        public readonly i32 Count => _count;
        public void Increment() { _count += 1; }
    }"#;
    let readonly_consumer = "using System.DependencyInjection; public sealed class Consumer { public readonly i32 Read(in Scope scope) { let value = scope.Resolve<MutableService>(); return value.Value.Count; } }";
    assert!(
        lower_project_with_runtime(&[
            NativeSource {
                name: "MutableService.ys",
                text: service
            },
            NativeSource {
                name: "Consumer.ys",
                text: readonly_consumer
            },
        ])
        .is_ok()
    );
    for body in [
        "let value = scope.Resolve<MutableService>(); value.Value.Increment(); return value.Value.Count;",
        "let mut value = scope.Resolve<MutableService>(); return value.Value.Count;",
        "let value = scope.Resolve<MutableService>(); let alias = value; return alias.Value.Count;",
        "let value = new Shared<MutableService>(new MutableService()); return value.Value.Count;",
        "let value = scope.Resolve<MutableService>(); let owned = value.Value; return owned.Count;",
    ] {
        let consumer = format!(
            "using System.DependencyInjection; public sealed class Consumer {{ public readonly i32 Read(in Scope scope) {{ {body} }} }}"
        );
        assert!(
            lower_project_with_runtime(&[
                NativeSource {
                    name: "MutableService.ys",
                    text: service
                },
                NativeSource {
                    name: "Consumer.ys",
                    text: &consumer
                },
            ])
            .is_err(),
            "{body}"
        );
    }
}

#[test]
fn borrowed_shared_handle_does_not_authorize_mutation_or_unchecked_escape() {
    let source = r#"public sealed class Consumer {
        public readonly i32 Valid(in Shared<i32> value) => value.Value;
    }"#;
    let input = NativeSource {
        name: "Consumer.ys",
        text: source,
    };
    assert!(lower_project(&[input]).is_ok());
    assert!(lower_project_with_runtime(&[input]).is_ok());
    for method in [
        "public readonly i32 Read(Shared<i32> value) => value.Value;",
        "public readonly Shared<i32> Escape(in Shared<i32> value) => value;",
        "public readonly i32 Read(in Shared<i32> value) { let alias = value; return alias.Value; }",
    ] {
        let source = format!("public sealed class Consumer {{ {method} }}");
        assert!(
            lower_project_with_runtime(&[NativeSource {
                name: "Consumer.ys",
                text: &source
            }])
            .is_err(),
            "{method}"
        );
    }
}

#[path = "native_di/async_resolution.rs"]
mod async_resolution;
#[path = "native_di/injected.rs"]
mod injected;

#[test]
fn native_optional_shared_rejects_unproven_binding_and_aliasing() {
    for body in [
        "let mut clock = scope.TryResolve<Clock>(); if (clock != null) return clock.Value.Ticks; return 0;",
        "let clock = scope.TryResolve<Clock>(); return clock.Value.Ticks;",
        "let clock = scope.TryResolve<Clock>(); let alias = clock; if (alias != null) return alias.Value.Ticks; return 0;",
        "let clock = scope.TryResolve<Clock>(); if (clock != null) { let clock = scope.Resolve<Clock>(); return clock.Value.Ticks; } return 0;",
    ] {
        let source = format!(
            "using System.DependencyInjection; public sealed class Consumer {{ public static i32 Read(in Scope scope) {{ {body} }} }}"
        );
        assert!(
            lower_project_with_runtime(&[
                NativeSource {
                    name: "Clock.ys",
                    text: CLOCK
                },
                NativeSource {
                    name: "Consumer.ys",
                    text: &source
                },
            ])
            .is_err(),
            "{source}"
        );
    }
}

#[path = "native_di/builder.rs"]
mod builder;
