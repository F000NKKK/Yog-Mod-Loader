//! Generated native object tables dispatch actual authored Yog Script methods
//! through the real SDK, across closed generic views of one class allocation.
use std::{fs, path::Path, process::Command};
use yog_script_build::native::{NativeSource, ProjectImports, lower_object_providers};

#[test]
fn native_object_provider_generated_from_actual_class() {
    let cases = [
        ("i8", "101i8"),
        ("i16", "1001i16"),
        ("i32", "100_001i32"),
        ("i64", "9_000_000_001i64"),
        ("u8", "201u8"),
        ("u16", "60_001u16"),
        ("u32", "4_000_000_001u32"),
        ("u64", "18_000_000_000_000_001u64"),
        ("f32", "1001.5f32"),
        ("f64", "1001.5f64"),
        ("bool", "true"),
    ];
    let mut implementation = String::from("public sealed class Echo : ICount");
    for (ty, _) in cases {
        implementation.push_str(&format!(", IEcho<{ty}>"));
    }
    implementation.push_str(" { private i32 _calls = 0; public readonly i32 Count() => _calls;");
    let mut calls = String::new();
    for (ty, value) in cases {
        implementation.push_str(&format!(
            "{ty} IEcho<{ty}>.Echo({ty} value) {{ _calls += 1; return value; }}"
        ));
        calls.push_str(&format!("let view = root.retain_view(\"test\", \"IEcho<{ty}>\").unwrap(); assert_eq!(root.reference().unwrap().object, view.reference().unwrap().object); assert_eq!(view.call_method::<_, {ty}>(\"test\", \"IEcho<{ty}>::Echo({ty}):{ty}\", Args {{ value: {value} }}), Some({value})); view.close();\n"));
    }
    implementation.push('}');
    let sources = [
        NativeSource {
            name: "IEcho.ys",
            text: "public interface IEcho<T> { T Echo(T value); }",
        },
        NativeSource {
            name: "ICount.ys",
            text: "public interface ICount { readonly i32 Count(); }",
        },
        NativeSource {
            name: "Echo.ys",
            text: &implementation,
        },
        NativeSource {
            name: "Other.ys",
            text: "public sealed class Other : IEcho<i32> { public i32 Echo(i32 value) => value * 2; }",
        },
    ];
    let generated =
        lower_object_providers(&sources, &["Echo", "Other"]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        generated
            .bindings
            .matches("__provide_bound_object_method")
            .count(),
        12
    );
    assert_eq!(generated.bindings.matches("OnceLock").count(), 4);
    // No authored import listing. The same compiled snapshot goes through
    // dependency discovery and the real checker used by CLI and editor.
    let bytes = yog_data::to_bytes(&generated.metadata);
    let decoded = yog_codegen_ys::interop::decode_import_metadata(&bytes).unwrap();
    assert_eq!(yog_data::to_bytes(&decoded), bytes);
    let mut imports = ProjectImports::default();
    imports.add_dependency("test", &decoded).unwrap();
    let objects = imports.object_imports("test").unwrap();
    assert_eq!(objects.views().count(), 12);
    assert_eq!(objects.templates().count(), 2);
    assert_eq!(imports.editor_sources().len(), 2);
    for (ty, _) in cases {
        let identity = format!("IEcho<{ty}>");
        let signature = format!("{identity}::Echo({ty}):{ty}");
        assert!(objects.address(&identity, &signature).is_some());
    }
    assert!(
        imports
            .lower(&[NativeSource {
                name: "Consumer.ys",
                text: "mod Consumer { public static i32 Run() => 1; }"
            }])
            .is_ok()
    );
    let reversed = lower_object_providers(&sources, &["Other", "Echo"]).unwrap();
    assert_eq!(yog_data::to_bytes(&reversed.metadata), bytes);
    assert_eq!(reversed.bindings, generated.bindings);

    let root = std::env::temp_dir().join(format!("yog-native-object-{}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let api = crates.join("yog-api").canonicalize().unwrap();
    let abi = crates.join("yog-abi").canonicalize().unwrap();
    fs::write(root.join("Cargo.toml"), format!("[package]\nname='native-object-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n", api.to_string_lossy(), abi.to_string_lossy())).unwrap();
    fs::copy(crates.join("../Cargo.lock"), root.join("Cargo.lock")).unwrap();
    let driver =
        include_str!("fixtures/native_objects/host.rs.txt").replace("// PRIMITIVE_CALLS", &calls);
    fs::write(
        root.join("src/main.rs"),
        format!(
            "{}\n{}\n{driver}",
            generated.authored.code, generated.bindings
        ),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("native-object-probe");
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", target)
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        generated.bindings
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn provider_selection_and_unsupported_ownership_are_checked() {
    let marker = NativeSource {
        name: "IMarker.ys",
        text: "public interface IMarker {}",
    };
    let object = NativeSource {
        name: "Marker.ys",
        text: "public sealed class Marker : IMarker {}",
    };
    let files = [marker, object];
    let generated =
        lower_object_providers(&files, &["Marker"]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.bindings.contains("table.view(\"IMarker\")"));
    let mut imports = ProjectImports::default();
    imports.add_dependency("test", &generated.metadata).unwrap();
    assert_eq!(imports.object_imports("test").unwrap().views().count(), 1);
    assert!(
        imports
            .lower(&[NativeSource {
                name: "Consumer.ys",
                text: "mod Consumer { public static i32 Run() => 1; }"
            }])
            .is_ok()
    );
    assert!(generated.bindings.contains("__provide_object_lifetime()"));
    assert!(!generated.bindings.contains("__provide_bound_object_method"));
    for selection in [
        &[][..],
        &["Marker", "Marker"][..],
        &["Foreign.Marker"][..],
        &["IMarker"][..],
    ] {
        assert!(lower_object_providers(&files, selection).is_err());
    }
    let contract = NativeSource {
        name: "IRead.ys",
        text: "public interface IRead { i32 Count(in i32[] values); }",
    };
    let reader = NativeSource {
        name: "Reader.ys",
        text: "public sealed class Reader : IRead { public i32 Count(in i32[] values) => values[0]; }",
    };
    assert!(yog_script_build::native::lower_project(&[contract, reader]).is_ok());
    assert!(lower_object_providers(&[contract, reader], &["Reader"]).is_err());
}
