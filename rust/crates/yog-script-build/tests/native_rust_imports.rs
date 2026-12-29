use yog_script_build::native::{NativeSource, lower_project};

const IMPORTS: &str =
    include_str!("../../yog-script-toolchain/src/script/native_tests/RustImports.ys.txt");
const POSITION: &str =
    include_str!("../../yog-script-toolchain/src/script/native_tests/ImportPosition.ys.txt");
const CALLER: &str =
    include_str!("../../yog-script-toolchain/src/script/native_tests/RustImportCaller.ys.txt");

#[test]
fn native_scalar_rust_imports_use_checked_class_declarations() {
    let source = lower_project(&[
        NativeSource {
            name: "ImportPosition.ys",
            text: POSITION,
        },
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
    assert!(source.code.contains(
        "::std::option::Option<::std::result::Result<::std::option::Option<u8>, String>>"
    ));
    assert!(
        source
            .code
            .contains("::yog_api::call_export_result::<_, ::std::option::Option<u8>, String>")
    );
    assert!(source.code.contains("::yog_api::call_export"));
    assert!(source.code.contains("probe"));
    assert!(source.code.contains("ys_One"));
    assert!(source.providers().is_empty());
    assert!(source.code.contains("YogImportWireImportPosition"));
    assert!(
        source
            .code
            .contains("arg0: String, arg1: i32, arg2: i32, arg3: i32")
    );
}

#[test]
fn native_rust_imports_reject_unproven_layouts_and_stateful_calls() {
    for imports in [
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
                    name: "ImportPosition.ys",
                    text: POSITION
                },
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

#[test]
fn text_record_imports_do_not_enable_general_record_semantics() {
    for caller in [
        "mod Caller { public static i32 Read(string dim) { var p = new ImportPosition(dim, 0, 0, 0); return PipeImports.Position(p); } }",
        "mod Caller { public static i32 Read(string dim) => PipeImports.Position(new ImportPosition(Dimension: dim, X: 0, Y: 0, Z: 0)); }",
        "mod Caller { public static ImportPosition Read(string dim) => new ImportPosition(dim, 0, 0, 0); }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "ImportPosition.ys",
                    text: POSITION
                },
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

#[test]
fn native_import_result_does_not_escape_its_checked_lexical_owner() {
    for caller in [
        "mod Caller { static bool Read() { let mut r = PipeImports.BadResult(); return r.IsOk(); } }",
        "mod Caller { static bool Read() { let r = PipeImports.BadResult(); let alias = r; return alias.IsOk(); } }",
        "mod Caller { static Result<u8, string> Read() => PipeImports.BadResult(); }",
        "mod Caller { static bool Read() { let r = PipeImports.BadResult(); { let alias = r; { let r = alias; return r.IsOk(); } } } }",
        "public class Caller { public static bool Read() => PipeImports.BadResult().IsOk(); }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "ImportPosition.ys",
                    text: POSITION
                },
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

#[test]
fn try_import_native_nullable_result_does_not_escape_lexical_owner() {
    let source = lower_project(&[
        NativeSource {
            name: "ImportPosition.ys",
            text: POSITION,
        },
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
    assert!(
        source
            .code
            .contains("Option<::std::result::Result<u8, String>>"),
        "{}",
        source.code
    );
    assert!(
        source
            .code
            .contains(".as_ref().expect(\"checked non-null Rust Result\")"),
        "{}",
        source.code
    );
    for caller in [
        "mod Caller { static bool Read() { let mut r = PipeImports.TryMissing(); return r == null; } }",
        "mod Caller { static bool Read() { let r = PipeImports.TryMissing(); let alias = r; return alias == null; } }",
        "mod Caller { static Result<u8, string>? Read() => PipeImports.TryMissing(); }",
        "mod Caller { static bool Read() { let r = PipeImports.TryMissing(); return r.IsOk(); } }",
        "public class Caller { public static bool Read() => PipeImports.TryMissing() == null; }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "ImportPosition.ys",
                    text: POSITION
                },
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

#[test]
fn native_error_text_preserves_checked_result_and_owned_optional_boundary() {
    let source = lower_project(&[
        NativeSource {
            name: "ImportPosition.ys",
            text: POSITION,
        },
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
    assert!(source.code.contains(".err()"));
    assert!(source.code.contains(".as_ref().err().cloned()"));
    assert!(
        source
            .code
            .contains("(v_reply).expect(\"checked non-null Rust Result\")")
    );
    assert!(source.code.contains("Some(String::from(\"unavailable\"))"));
    for caller in [
        "mod Caller { static string? Read() { let r = PipeImports.TryMissing(); return r.ErrorOrNull(); } }",
        "mod Caller { static string? Read() { let r = PipeImports.TryMissing(); if (r == null) { return null; } let error = r.ErrorOrNull(); let alias = error; return alias; } }",
        "mod Caller { [Provide(\"m:f\")] static string? Read() => PipeImports.BadResult().ErrorOrNull(); }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: "ImportPosition.ys",
                    text: POSITION
                },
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

#[test]
fn checked_rust_result_imports_may_be_discarded_by_call_statement() {
    let source = lower_project(&[
        NativeSource {
            name: "ImportPosition.ys",
            text: POSITION,
        },
        NativeSource {
            name: "Imports.ys",
            text: IMPORTS,
        },
        NativeSource {
            name: "Caller.ys",
            text: r#"
mod Caller {
    public static void Discard(string dim, u8 value) {
        PipeImports.Emit(new ImportPosition(dim, 1, 2, 3), value);
        PipeImports.TryEmit(new ImportPosition(dim, 1, 2, 3), value);
    }
}
"#,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        source
            .code
            .matches("let _ = YsPipeImports::ys_Emit(")
            .count(),
        1
    );
    assert_eq!(
        source
            .code
            .matches("let _ = YsPipeImports::ys_TryEmit(")
            .count(),
        1
    );
    let source = r#"public sealed class Caller {
        public static void Discard(string dim, u8 value) {
            PipeImports.TryEmit(new ImportPosition(dim, 1, 2, 3), value);
        }
    }"#;
    assert!(
        lower_project(&[
            NativeSource {
                name: "ImportPosition.ys",
                text: POSITION
            },
            NativeSource {
                name: "Imports.ys",
                text: IMPORTS
            },
            NativeSource {
                name: "Caller.ys",
                text: source
            },
        ])
        .is_err()
    );
}

#[test]
fn narrow_native_rust_import_signatures_preserve_exact_wire_widths() {
    for ty in ["i8", "i16", "u16"] {
        let imports = format!(
            r#"using Yog.Native; public class PipeImports {{ [Import("probe:echo")] public static extern {ty} Echo({ty} x); }}"#
        );
        let caller =
            format!("mod Caller {{ public static {ty} Echo({ty} x) => PipeImports.Echo(x); }}");
        let result = lower_project(&[
            NativeSource {
                name: "Imports.ys",
                text: &imports,
            },
            NativeSource {
                name: "Caller.ys",
                text: &caller,
            },
        ])
        .unwrap_or_else(|error| panic!("{error:#?}"));
        assert!(
            result.code.contains(&format!("v_x: {ty}")),
            "{}",
            result.code
        );
        assert!(
            result.code.contains(&format!("call_export::<_, {ty}>")),
            "{}",
            result.code
        );
    }
}
