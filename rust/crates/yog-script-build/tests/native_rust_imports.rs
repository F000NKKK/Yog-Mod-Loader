use yog_script_build::native::{NativeSource, lower_project};

const IMPORTS: &str =
    include_str!("../../yog-script-toolchain/src/script/native_tests/RustImports.ys.txt");
const CALLER: &str =
    include_str!("../../yog-script-toolchain/src/script/native_tests/RustImportCaller.ys.txt");

#[test]
fn native_scalar_rust_imports_use_checked_class_declarations() {
    let source = lower_project(&[
        NativeSource {
            name: "Imports.ys",
            text: IMPORTS,
        },
        NativeSource {
            name: "Caller.ys",
            text: CALLER,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(source.requires_sdk());
    assert!(source.code.contains("::yog_api::call_export"));
    assert!(source.code.contains("probe"));
    assert!(source.code.contains("ys_One"));
    assert!(source.providers().is_empty());
}

#[test]
fn native_rust_imports_reject_unproven_layouts_and_stateful_calls() {
    for imports in [
        r#"using Yog.Native; public class PipeImports { [Import("probe:bad")] public static extern u64 Bad(u64 x); }"#,
        r#"using Yog.Native; public class PipeImports { [Import("probe:bad")] public static extern i32[] Bad(i32[] x); }"#,
        r#"using Yog.Native; public class PipeImports { [Import("probe:bad")] public static extern string Bad(); }"#,
        r#"using Yog.Native; public class PipeImports { [Import("probe:bad")] public static extern i32? Bad(); }"#,
        r#"using Yog.Native; public class PipeImports { [Import("no_namespace")] public static extern i32 Bad(); }"#,
        r#"using Yog.Native; public class PipeImports { [Service("probe:bad")] public static extern i32 Bad(); }"#,
        r#"using Yog.Native; public sealed class PipeImports { [Import("probe:bad")] public extern i32 Bad(); }"#,
    ] {
        assert!(
            lower_project(&[NativeSource {
                name: "Imports.ys",
                text: imports
            }])
            .is_err(),
            "{imports}"
        );
    }
    for caller in [
        "mod Caller { Caller() { Server.Tick += Tick; } void Tick(Server.TickArgs e) { PipeImports.Clear(); } }",
        "public class Caller { public static i32 Read() => PipeImports.Zero(); }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Imports.ys",
                    text: IMPORTS
                },
                NativeSource {
                    name: "Caller.ys",
                    text: caller
                },
            ])
            .is_err(),
            "{caller}"
        );
    }
}
