//! Generated native object tables dispatch actual authored Yog Script methods
//! through the real SDK, across closed generic views of one class allocation.
use std::{fs, path::Path, process::Command};
use yog_script_build::native::{NativeSource, ProjectImports, lower_object_providers};

// Compiled SDK request metadata, not request shapes inferred from source.
use yog_api::{ObjectLease, import, yog_export};

#[yog_export]
enum FactoryMode {
    Idle,
    #[data(rename = "wire-active")]
    Active,
}

#[yog_export]
struct FactoryHeader {
    #[data(rename = "display-name")]
    name: String,
    mode: FactoryMode,
}

#[yog_export]
struct FactoryPacket {
    header: FactoryHeader,
    data: Vec<u8>,
}

#[yog_export]
struct FactoryOnly {
    header: FactoryHeader,
    sequence: u64,
}
import! {
    from "test" {
        pub fn open(value: i32) -> ObjectLease;
        pub fn find(tag: String, present: bool) -> Option<ObjectLease>;
        pub fn from_packet(packet: FactoryPacket, marker: String) -> ObjectLease;
        pub fn from_only(value: FactoryOnly) -> ObjectLease;
        pub fn inspect(packet: FactoryPacket) -> std::result::Result<u64, String>;
    }
}
import! {
    from "second" {
        pub fn open(value: i32) -> ObjectLease;
    }
}

import! {
    from "unrelated" {
        pub fn open(value: i32) -> ObjectLease;
    }
}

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
    let mut implementation = String::from("public sealed class Echo : ICombined");
    for (ty, _) in cases {
        if ty != "i32" {
            implementation.push_str(&format!(", IEcho<{ty}>"));
        }
    }
    implementation.push_str(" { private i32 _calls = 0; public readonly i32 Count() => _calls; public readonly i32 Combine(i32 left, i32 right) => left * 100 + right;");
    let mut calls = String::new();
    let mut reader = String::from("public sealed class Reader {");
    for (index, (ty, value)) in cases.iter().copied().enumerate() {
        reader.push_str(&format!(
            "public static {ty} Read{index}(ref IEcho<{ty}> view, {ty} value) => view.Echo(value);"
        ));
        implementation.push_str(&format!(
            "{ty} IEcho<{ty}>.Echo({ty} value) {{ _calls += 1; return value; }}"
        ));
        calls.push_str(&format!("let view = root.retain_view(\"test\", \"IEcho<{ty}>\").unwrap(); assert_eq!(root.reference().unwrap().object, view.reference().unwrap().object); assert_eq!(view.call_method::<_, {ty}>(\"test\", \"IEcho<{ty}>::Echo({ty}):{ty}\", Args {{ value: {value} }}), Some({value})); view.close();\n"));
    }
    implementation.push('}');
    reader.push_str("public static i32 Count(in ICount view) => view.Count(); public static i32 Combine(in ICount view, i32 left, i32 right) => view.Combine(left, right); public static i32 Combined(ref ICombined view) => view.Echo(55); }");
    let sources = [
        NativeSource {
            name: "IEcho.ys",
            text: "public interface IEcho<T> { T Echo(T value); }",
        },
        NativeSource {
            name: "ICount.ys",
            text: "public interface ICount { readonly i32 Count(); readonly i32 Combine(i32 left, i32 right); }",
        },
        NativeSource {
            name: "IMarker.ys",
            text: "public interface IMarker {}",
        },
        NativeSource {
            name: "ICombined.ys",
            text: "public interface ICombined : IMarker, ICount, IEcho<i32> {}",
        },
        NativeSource {
            name: "Echo.ys",
            text: &implementation,
        },
        NativeSource {
            name: "Other.ys",
            text: "public sealed class Other : IEcho<i32> { public i32 Echo(i32 value) => value * 2; }",
        },
        NativeSource {
            name: "Reader.ys",
            text: &reader,
        },
    ];
    let generated =
        lower_object_providers(&sources, &["Echo", "Other"]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        generated
            .bindings
            .matches("__provide_bound_object_method")
            .count(),
        16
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
    assert_eq!(objects.views().count(), 14);
    assert_eq!(objects.templates().count(), 4);
    assert_eq!(imports.editor_sources().len(), 4);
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
    let reader = NativeSource {
        name: "Reader.ys",
        text: &reader,
    };
    // Compile the consumer separately, including dependency declarations.
    // No provider Rust traits or hand-written proxy implementations are used.
    let consumer = imports
        .lower_object_consumer("test", &[reader])
        .unwrap_or_else(|e| panic!("{e:#?}"));
    let mut local_calls = String::new();
    for (i, (ty, value)) in cases.iter().copied().enumerate() {
        let local = &generated.views[&format!("IEcho<{ty}>")];
        local_calls.push_str(&format!("let mut view = {local}::from_instance(local.clone()).unwrap(); assert_eq!(YsReader::ys_Read{i}(&mut view, {value}), {value}); assert!(view.owner().same_instance(&local));\n"));
    }
    let local_count = &generated.views["ICount"];
    local_calls.push_str(&format!("let local_count = {local_count}::from_instance(local.clone()).unwrap(); assert_eq!(YsReader::ys_Count(&local_count), 11); assert!({local_count}::from_instance(__yog_own_Other(YsOther::new())).is_none());"));
    let mut factory_metadata = test::__yog_import_metadata();
    factory_metadata.object_interfaces = decoded.object_interfaces.clone();
    factory_metadata.object_templates = decoded.object_templates.clone();
    factory_metadata.object_results = Some(vec![
        yog_api::event::bus::ObjectResultContract {
            address: "test:open".into(),
            identity: "ICombined".into(),
            nullable: false,
        },
        yog_api::event::bus::ObjectResultContract {
            address: "test:find".into(),
            identity: "ICombined".into(),
            nullable: true,
        },
        yog_api::event::bus::ObjectResultContract {
            address: "test:from_packet".into(),
            identity: "ICombined".into(),
            nullable: false,
        },
        yog_api::event::bus::ObjectResultContract {
            address: "test:from_only".into(),
            identity: "ICombined".into(),
            nullable: false,
        },
    ]);
    let mut factory_imports = ProjectImports::default();
    factory_imports
        .add_dependency("test", &factory_metadata)
        .unwrap();
    assert!(!factory_imports.unsupported().contains_key("test:open"));
    assert!(!factory_imports.unsupported().contains_key("test:find"));
    assert!(
        !factory_imports
            .unsupported()
            .contains_key("test:from_packet")
    );
    assert!(!factory_imports.unsupported().contains_key("test:from_only"));
    let generated_declarations = factory_imports.editor_sources();
    let factory_decl = generated_declarations
        .iter()
        .find(|(_, source)| source.contains("extern ICombined Open("))
        .expect("ordinary factory declaration");
    assert!(factory_decl.1.contains("extern ICombined? Find("));
    assert!(factory_decl.1.contains("[Import(\"test:open\")]"));
    assert!(factory_decl.1.contains("[Import(\"test:find\")]"));
    let unused = factory_imports
        .lower(&[NativeSource {
            name: "Unused.ys",
            text: "mod Unused { public static i32 Run() => 5; }",
        }])
        .unwrap();
    assert!(!unused.requires_sdk());
    assert!(!unused.code.contains("RemoteObject"));
    let factory_consumer = factory_imports
        .lower_object_consumer("test", &[reader])
        .unwrap();
    assert_eq!(consumer.proxies.code, factory_consumer.proxies.code);
    // Two independently resolved dependency contracts expose the same
    // nominal interface. They must use the same Rust facade, not
    // incompatible provider-specific types. The second provider does
    // not advertise the other independent views.
    let mut second = second::__yog_import_metadata();
    second.object_interfaces = Some(
        decoded
            .object_interfaces
            .as_ref()
            .unwrap()
            .iter()
            .filter(|v| v.identity == "ICombined")
            .cloned()
            .collect(),
    );
    second.object_templates = decoded.object_templates.clone();
    second.object_results = Some(vec![yog_api::event::bus::ObjectResultContract {
        address: "second:open".into(),
        identity: "ICombined".into(),
        nullable: false,
    }]);
    factory_imports.add_dependency("second", &second).unwrap();
    // A real checked declaration with a valid factory carrier but a
    // currently unsupported native member. It must not block unrelated
    // factory calls, or change ordinary source diagnostics.
    let text = "public interface IUnrelated { readonly string Text(); }";
    let parsed = yog_script_analyze::parse("IUnrelated.ys", text);
    let declarations =
        yog_script_analyze::declarations("IUnrelated.ys", text, yog_script_analyze::Env::default());
    let mut unrelated = unrelated::__yog_import_metadata();
    unrelated.object_templates = Some(vec![
        yog_script_analyze::describe_object_interface_template(
            "IUnrelated.ys",
            text,
            &parsed.file,
            &[],
            "IUnrelated",
            0,
        )
        .unwrap(),
    ]);
    unrelated.object_interfaces = Some(vec![
        yog_script_analyze::describe_object_interface_identity("IUnrelated", &[&declarations])
            .unwrap(),
    ]);
    unrelated.object_results = Some(vec![yog_api::event::bus::ObjectResultContract {
        address: "unrelated:open".into(),
        identity: "IUnrelated".into(),
        nullable: false,
    }]);
    factory_imports
        .add_dependency("unrelated", &unrelated)
        .unwrap();
    let wrong_source = NativeSource {
        name: "Typo.ys",
        text: "mod Typo { public static i32 Run() => missing; }",
    };
    let expected = ProjectImports::default()
        .lower(&[wrong_source])
        .err()
        .expect("invalid source");
    let actual = factory_imports
        .lower(&[wrong_source])
        .err()
        .expect("invalid source");
    assert_eq!(format!("{expected:?}"), format!("{actual:?}"));
    let unsupported = NativeSource {
        name: "Unsupported.ys",
        text: "mod Unsupported { public static i32 Run() { let view = Unrelated.Open(5); return 5; } }",
    };
    let error = factory_imports
        .lower(&[unsupported])
        .err()
        .expect("unsupported selected interface");
    assert!(
        format!("{error:?}").contains("<object-proxies>"),
        "{error:?}"
    );

    let compound = NativeSource {
        name: "Compound.ys",
        text: r#"using System.Collections.Generic;
mod Compound {
    public static i32 RunCompound(string name) {
        let mut data = new List<u8>();
        data.Add(255u8);
        data.Add(7u8);
        let packet = new FactoryPacket(new FactoryHeader(name, FactoryMode.Active), move data);
        let inspected = Test.Inspect(packet);
        if (inspected == null || inspected.IsErr() || inspected.Unwrap() != 262u64) { return -1; }
        let mut owner = Test.FromPacket(packet, "marker");
        let reflected = Reader.Combined(ref owner);
        return Reader.Count(in owner) + reflected - 55;
    }
    public static i32 FactoryOnlyValue(string name) {
        let value = new FactoryOnly(new FactoryHeader(name, FactoryMode.Active), 18446744073709551615u64);
        let owner = Test.FromOnly(value);
        return Reader.Count(in owner);
    }
}"#,
    };
    let ordinary = factory_imports.lower(&[NativeSource {
        name: "Runner.ys",
        text: "mod Runner { public static i32 Run(i32 seed) { let mut view = Test.Open(seed); let first = view.Echo(55); let mut next = move view; let second = Reader.Combined(ref next); return Reader.Count(in next) + first + second - 110; } public static i32 RunSecond(i32 seed) { let mut view = Second.Open(seed); let echoed = Reader.Combined(ref view); return view.Count() + echoed - 55; } public static i32 RunOptional(string tag, bool present) { let view = Test.Find(tag, present); let mut next = move view; if (next != null) { let echoed = Reader.Combined(ref next); return Reader.Count(in next) + next.Count() + echoed - 57; } return -1; } public static bool Missing() => Test.Find(\"none\", false) == null; }",
    }, reader, compound]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(ordinary.requires_sdk());
    for name in ["FactoryHeader", "FactoryPacket", "FactoryOnly"] {
        assert_eq!(
            ordinary
                .code
                .matches(&format!("pub struct YogImportWire{name}"))
                .count(),
            1
        );
    }
    assert_eq!(
        ordinary
            .code
            .matches("pub enum YogImportWireFactoryMode")
            .count(),
        1
    );
    assert!(!ordinary.code.contains("v_packet.clone()"));

    assert!(ordinary.code.contains("let mut v_next = v_view;"));
    assert!(!ordinary.code.contains("v_view.clone()"));
    assert!(
        ordinary
            .code
            .contains("as_mut().expect(\"checked non-null object\")")
    );
    assert!(
        ordinary
            .code
            .contains("as_ref().expect(\"checked non-null object\")")
    );
    for text in [
        "mod Refuse { public static i32 Run() { let view = Test.Find(\"none\", false); return view.Count(); } }",
        "mod Refuse { public static i32 Run() { let view = Test.Find(\"none\", false); let alias = view; return 0; } }",
        "mod Refuse { public static i32 Run() { let view = Test.Find(\"none\", false); if (view != null) { return Reader.Combined(ref view); } return 0; } }",
    ] {
        assert!(
            factory_imports
                .lower(&[
                    NativeSource {
                        name: "Refuse.ys",
                        text
                    },
                    reader
                ])
                .is_err(),
            "{text}"
        );
    }
    assert!(!ordinary.code.contains("IUnrelated"));
    assert!(!ordinary.code.contains("unrelated:open"));
    assert_eq!(ordinary.code.matches("pub struct __YogView").count(), 1);
    let union = factory_imports
        .lower_object_consumers(&["second", "test"], &[reader])
        .unwrap();
    let reversed_union = factory_imports
        .lower_object_consumers(&["test", "second"], &[reader])
        .unwrap();
    assert_eq!(union.proxies.code, reversed_union.proxies.code);
    assert_eq!(union.proxies.views, factory_consumer.proxies.views);
    assert_eq!(
        union.proxies.code.matches("pub struct __YogView").count(),
        union.proxies.views.len()
    );
    assert_eq!(
        union
            .proxies
            .code
            .matches("owner.is_from(\"second\")")
            .count(),
        1
    );
    let facade = &union.proxies.views["ICombined"];
    let (_, second_code) = union.proxies.factory("second:open").unwrap();
    assert!(second_code.contains(&format!("Option<super::{facade}>")));
    assert!(union.proxies.factory("missing:open").is_err());
    let proxies = &union.proxies;
    let (open, open_code) = proxies.factory("test:open").unwrap();
    let (find, find_code) = proxies.factory("test:find").unwrap();
    assert_eq!(open.parameters[0].ty, "i32");
    assert_eq!(find.parameters.len(), 2);
    let mut wrong = factory_metadata.clone();
    wrong
        .requests
        .iter_mut()
        .find(|r| r.address == "test:find")
        .unwrap()
        .parameters
        .reverse();
    assert!(factory_imports.add_dependency("test", &wrong).is_err());
    let mut wrong_imports = ProjectImports::default();
    wrong_imports.add_dependency("test", &wrong).unwrap();
    assert!(
        wrong_imports
            .editor_sources()
            .iter()
            .all(|(_, source)| !source.contains("extern ICombined? Find("))
    );
    let wrong_consumer = wrong_imports
        .lower_object_consumer("test", &[reader])
        .unwrap();
    assert!(wrong_consumer.proxies.factory("test:find").is_err());
    assert!(wrong_consumer.proxies.factory("test:open").is_ok());
    assert!(proxies.factory("other:open").is_err());
    assert!(consumer.proxies.factory("test:open").is_err());

    let factory_code = format!(
        "pub(super) mod open_factory {{ {open_code} }}\npub(super) mod find_factory {{ {find_code} }}\npub(super) mod second_factory {{ {second_code} }}"
    );
    let mut proxy_calls = String::new();
    let mut cross_unit_calls = String::from("let cross = __yog_own_Echo(YsEcho::new());");
    for (i, (ty, value)) in cases.iter().copied().enumerate() {
        let proxy = &proxies.views[&format!("IEcho<{ty}>")];
        cross_unit_calls.push_str(&format!("let mut view = consumer::{proxy}::from_instance(cross.clone()).unwrap(); assert_eq!(consumer::YsReader::ys_Read{i}(&mut view, {value}), {value}); assert!(view.owner().same_instance(&cross));\n"));
    }
    let cross_count = &proxies.views["ICount"];
    cross_unit_calls.push_str(&format!("let view = consumer::{cross_count}::from_instance(cross.clone()).unwrap(); assert_eq!(consumer::YsReader::ys_Count(&view), 11); assert_eq!(consumer::YsReader::ys_Combine(&view, 7, 42), 742); assert!(consumer::{cross_count}::from_instance(__yog_own_Other(YsOther::new())).is_none());"));
    local_calls.push_str(&cross_unit_calls);
    for (i, (ty, value)) in cases.iter().copied().enumerate() {
        let proxy = &proxies.views[&format!("IEcho<{ty}>")];
        proxy_calls.push_str(&format!("let mut view = consumer::{proxy}::from_owner(owner.clone()).unwrap(); assert_eq!(consumer::YsReader::ys_Read{i}(&mut view, {value}), {value}); assert!(view.owner().same_instance(&yog_api::ObjectInstance::remote(owner.clone())));\n"));
    }
    let count = &proxies.views["ICount"];
    let combined = &proxies.views["ICombined"];
    proxy_calls.push_str("assert!(consumer::second_factory::invoke(17).is_none()); let mut view = consumer::open_factory::invoke(17).unwrap(); assert_eq!(consumer::YsReader::ys_Count(&view), 17); assert_eq!(consumer::YsReader::ys_Combined(&mut view), 55); assert_eq!(consumer::YsReader::ys_Count(&view), 18); assert!(consumer::find_factory::invoke(::std::borrow::Cow::Borrowed(\"none\"), false).unwrap().is_none()); let found_view = consumer::find_factory::invoke(::std::borrow::Cow::Borrowed(\"タグ\"), true).unwrap().unwrap(); assert!(!found_view.owner().same_instance(view.owner())); assert_eq!(consumer::YsReader::ys_Count(&found_view), 1); drop(found_view); drop(view);");
    let marker = &proxies.views["IMarker"];
    let remote_local = &generated.views["ICombined"];
    proxy_calls.push_str(&format!("let cross_remote = yog_api::ObjectInstance::remote(yog_api::RemoteObject::adopt(\"test\", open(2)).unwrap()); let mut local_view = {remote_local}::from_instance(cross_remote.clone()).unwrap(); assert_eq!(YsReader::ys_Combined(&mut local_view), 55); assert_eq!(YsReader::ys_Count(&local_view), 3); assert_eq!(YsReader::ys_Combine(&local_view, 7, 42), 742); assert!(local_view.owner().same_instance(&cross_remote)); drop(local_view); drop(cross_remote);"));
    proxy_calls.push_str(&format!("let count = consumer::{count}::from_owner(owner.clone()).unwrap(); assert_eq!(consumer::YsReader::ys_Count(&count), 278); let mut combined = consumer::{combined}::from_owner(owner.clone()).unwrap(); assert_eq!(consumer::YsReader::ys_Combined(&mut combined), 55); assert_eq!(consumer::YsReader::ys_Count(&count), 279); let marker = consumer::{marker}::from_owner(owner.clone()).unwrap(); assert!(marker.owner().same_instance(combined.owner())); assert!(consumer::{count}::from_owner(other_owner.clone()).is_none()); drop(marker); drop(count); drop(combined); drop(owner); drop(other_owner);"));
    let probe = NativeSource {
        name: "Probe.ys",
        text: "mod Probe { public static i32 Run() => 1; }",
    };
    assert!(imports.lower_object_consumer("missing", &[probe]).is_err());
    let mut missing_marker = decoded.clone();
    missing_marker
        .object_interfaces
        .as_mut()
        .unwrap()
        .retain(|view| view.identity != "IMarker");
    let mut incomplete = ProjectImports::default();
    incomplete.add_dependency("test", &missing_marker).unwrap();
    let derived_only = incomplete.lower_object_consumer("test", &[probe]).unwrap();
    assert!(!derived_only.proxies.views.contains_key("IMarker"));
    assert!(derived_only.proxies.code.contains("impl YsIMarker for "));
    assert!(derived_only.proxies.views.contains_key("ICombined"));
    let mut unverified = decoded.clone();
    unverified.object_templates = None;
    let mut incomplete = ProjectImports::default();
    incomplete.add_dependency("test", &unverified).unwrap();
    // Even exact authored declarations cannot substitute for dependency
    // declaration metadata when generating an owned proxy.
    assert!(
        incomplete
            .lower_object_consumer("test", &sources[..4])
            .is_err()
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
    let driver = concat!(include_str!("fixtures/native_objects/transport.rs.txt"), include_str!("fixtures/native_objects/host.rs.txt"))
        .replace("LOCAL_COMBINED_VIEW", &generated.views["ICombined"])
        .replace("COUNT_VIEW", count)
        .replace("// LOCAL_CALLS", &local_calls)
        .replace("// PRIMITIVE_CALLS", &calls)
        .replace("// PROXY_CALLS", &proxy_calls)
        .replace("// ORDINARY_TEST", "assert_eq!(ordinary::ys_Run(17), 19); assert_eq!(ordinary::ys_RunOptional(\"none\", false), -1); assert_eq!(ordinary::ys_RunOptional(\"タグ\", true), 2); assert!(ordinary::ys_Missing()); assert_eq!(FIND_CALLS.load(std::sync::atomic::Ordering::Relaxed), 3); assert_eq!(ordinary::ys_RunCompound(\"タグ\"), 4); assert_eq!(ordinary::ys_FactoryOnlyValue(\"タグ\"), 5);")
        .replace(
            "// ORDINARY_SECOND",
            "assert_eq!(ordinary::ys_RunSecond(17), 18); assert!(std::panic::catch_unwind(ordinary::ys_Missing).is_err()); assert_eq!(FIND_CALLS.load(std::sync::atomic::Ordering::Relaxed), 0);",
        );
    fs::write(
        root.join("src/main.rs"),
        format!(
            "{}\n{}\nmod consumer {{ {}\n{}\n{factory_code} }}\nmod ordinary {{ {} }}\n{driver}",
            generated.authored.code,
            generated.bindings,
            consumer.authored.code,
            proxies.code,
            ordinary.code
        ),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("native-object-probe");
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", &target)
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        generated.bindings
    );
    let second = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", &target)
        .args(["run", "--offline", "--quiet", "--", "second"])
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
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
    let errors = lower_object_providers(&[contract, reader], &["Reader"])
        .err()
        .unwrap();
    assert!(
        format!("{errors:?}").contains("unsupported native object method ownership"),
        "{errors:#?}"
    );
}

#[test]
fn authored_live_input_uses_exact_owner_through_generated_provider_and_consumer() {
    let sources = [
        NativeSource {
            name: "ITarget.ys",
            text: "public interface ITarget { readonly i32 Read(); }",
        },
        NativeSource {
            name: "IUse.ys",
            text: "public interface IUse { i32 Add(in ITarget target, i32 seed); }",
        },
        NativeSource {
            name: "Target.ys",
            text: "public sealed class Target : ITarget { public readonly i32 Read() => 5; }",
        },
        NativeSource {
            name: "Receiver.ys",
            text: "public sealed class Receiver : IUse { private i32 total = 0; public i32 Add(in ITarget target, i32 seed) { total += target.Read() + seed; return total; } }",
        },
    ];
    // A parameter-only contract is generated from verified metadata, not
    // advertised as an independently obtainable receiver.
    let receiver_only = lower_object_providers(&sources, &["Receiver"]).unwrap();
    let mut restricted = ProjectImports::default();
    restricted
        .add_dependency("test", &receiver_only.metadata)
        .unwrap();
    assert_eq!(
        restricted.object_imports("test").unwrap().views().count(),
        1
    );
    let referenced = restricted
        .lower_object_consumer(
            "test",
            &[NativeSource {
                name: "Probe.ys",
                text: "mod Probe { public static i32 Run() => 1; }",
            }],
        )
        .unwrap();
    let target_only = &referenced.proxies.views["ITarget"];
    assert!(
        referenced
            .proxies
            .code
            .contains(&format!("impl {target_only} {{"))
    );
    assert!(
        !referenced
            .proxies
            .code
            .contains(&format!("impl {target_only} {{\n    pub fn from_owner"))
    );
    let generated = lower_object_providers(&sources, &["Receiver", "Target"])
        .unwrap_or_else(|e| panic!("{e:#?}"));
    let mut imports = ProjectImports::default();
    imports.add_dependency("test", &generated.metadata).unwrap();
    let consumer = imports.lower_object_consumer("test", &[NativeSource {
        name: "Reader.ys",
        text: "public sealed class Reader { public static i32 Run(ref IUse receiver, in ITarget target, i32 seed) => receiver.Add(in target, seed); }",
    }]).unwrap_or_else(|e| panic!("{e:#?}"));
    let target_view = &generated.views["ITarget"];
    let remote_target = &consumer.proxies.views["ITarget"];
    let remote_receiver = &consumer.proxies.views["IUse"];
    let authored_local = imports.lower_object_consumer("test", &[
        NativeSource { name: "LocalTarget.ys", text: "public sealed class LocalTarget : ITarget { private i32 value = 5; public readonly i32 Read() => value; public void Increment(i32 delta) { value += delta; } }" },
        NativeSource { name: "LocalReader.ys", text: "public sealed class LocalReader { public static i32 Run(ref IUse receiver) { let mut target = new LocalTarget(); let first = receiver.Add(in target, 2); target.Increment(4); return first * 100 + receiver.Add(in target, 3); } }" },
    ]).unwrap_or_else(|e| panic!("authored local instance must lower: {e:#?}"));
    // A concrete local class is promoted to a locked owner when it crosses
    // the configured interface boundary. The inline-class permission to call
    // other modules must not accidentally apply while its owner is locked.
    let locked_module_call = imports.lower_object_consumer("test", &[
        NativeSource { name: "Helper.ys", text: "mod Helper { public static i32 Read(i32 value) => value; }" },
        NativeSource { name: "LocalTarget.ys", text: "public sealed class LocalTarget : ITarget { private i32 value = 5; public readonly i32 Read() => Helper.Read(value); public void Increment(i32 delta) { value += delta; } }" },
        NativeSource { name: "LocalReader.ys", text: "public sealed class LocalReader { public static i32 Run(ref IUse receiver) { let mut target = new LocalTarget(); let first = receiver.Add(in target, 2); target.Increment(4); return first * 100 + receiver.Add(in target, 3); } }" },
    ]);
    let diagnostics = locked_module_call
        .err()
        .expect("promoted owners must reject unchecked module calls");
    assert!(
        format!("{diagnostics:?}").contains("unsupported native call receiver"),
        "{diagnostics:#?}"
    );
    let local_receiver = &authored_local.proxies.views["IUse"];
    // Ordinary imported factories select the exact receiver contract. The
    // concrete class needs no manual interface wrapper or registration.
    let mut factory_metadata = test::__yog_import_metadata();
    factory_metadata.object_interfaces = receiver_only.metadata.object_interfaces.clone();
    factory_metadata.object_templates = receiver_only.metadata.object_templates.clone();
    factory_metadata.object_results = Some(vec![yog_api::event::bus::ObjectResultContract {
        address: "test:open".into(),
        identity: "IUse".into(),
        nullable: false,
    }]);
    let mut factory_imports = ProjectImports::default();
    factory_imports
        .add_dependency("test", &factory_metadata)
        .unwrap();
    let ordinary = factory_imports.lower(&[
        NativeSource { name: "LocalTarget.ys", text: "public sealed class LocalTarget : ITarget { private i32 value = 5; public readonly i32 Read() => value; public void Increment(i32 delta) { value += delta; } }" },
        NativeSource { name: "Runner.ys", text: "mod Runner { public static i32 Run() { let mut receiver = Test.Open(0); let mut target = new LocalTarget(); let mut plain = new LocalTarget(); plain.Increment(10); let first = receiver.Add(in target, 2); target.Increment(target.Read()); return first * 100 + receiver.Add(in target, 3) + plain.Read(); } }" },
    ]).unwrap_or_else(|e| panic!("ordinary authored owner must lower: {e:#?}"));
    assert!(ordinary.registers_object_owners());
    assert!(ordinary.requires_sdk());
    assert!(ordinary.prelude().contains("mod __yog_authored_owners"));
    assert!(ordinary.prelude().contains("pub trait YsITarget"));
    assert!(
        ordinary
            .fragments()
            .map(|(name, _)| name)
            .eq(["LocalTarget.ys", "Runner.ys"])
    );
    assert!(
        ordinary
            .code
            .contains("let mut v_plain = YsLocalTarget::new()")
    );
    assert!(
        ordinary
            .code
            .contains("let v_target = __yog_authored_owners::__yog_own_LocalTarget(")
    );
    let unused = factory_imports
        .lower(&[NativeSource {
            name: "Unused.ys",
            text: "mod Unused { public static i32 Run() => 5; }",
        }])
        .unwrap();
    assert!(!unused.registers_object_owners());
    assert!(!unused.requires_sdk());
    let driver = format!(
        r#"
struct Demo;
impl yog_api::Mod for Demo {{
    fn register(registry: &mut yog_api::Registry) {{
        assert!(__yog_register_object_methods(registry));
    }}
}}
yog_api::export_mod!(Demo);
#[yog_api::yog_export]
fn open(value: i32) -> yog_api::ObjectLease {{
    assert_eq!(value, 0);
    __yog_own_Receiver(YsReceiver::new()).publish("IUse").unwrap()
}}
fn main() {{
    let target = __yog_own_Target(YsTarget::new());
    let owner = __yog_own_Receiver(YsReceiver::new());
    let local_target = {target_view}::from_instance(target.clone()).unwrap();
    assert!(local_target.owner().same_instance(&target));
    let input = consumer::{remote_target}::from_instance(target.clone()).unwrap();
    let mut receiver = consumer::{remote_receiver}::from_instance(owner.clone()).unwrap();
    assert_eq!(consumer::YsReader::ys_Run(&mut receiver, &input, 2), 7);
    assert_eq!(consumer::YsReader::ys_Run(&mut receiver, &input, 3), 15);
    assert!(unsafe {{ yog_mod_register_v2(&API, c"test".as_ptr()) }});
    let remote = yog_api::RemoteObject::adopt("test", owner.publish("IUse").unwrap()).unwrap();
    let mut receiver = consumer::{remote_receiver}::from_owner(remote).unwrap();
    assert_eq!(consumer::YsReader::ys_Run(&mut receiver, &input, 4), 24);
    assert!(input.owner().same_instance(&target));
    assert!(consumer::{remote_target}::from_instance(owner).is_none());
    let new_owner = __yog_own_Receiver(YsReceiver::new());
    let mut local_receiver = authored_local::{local_receiver}::from_instance(new_owner.clone()).unwrap();
    assert_eq!(authored_local::YsLocalReader::ys_Run(&mut local_receiver), 719);
    let other_owner = __yog_own_Receiver(YsReceiver::new());
    let remote = yog_api::RemoteObject::adopt("test", other_owner.publish("IUse").unwrap()).unwrap();
    let mut remote_receiver = authored_local::{local_receiver}::from_owner(remote).unwrap();
    assert_eq!(authored_local::YsLocalReader::ys_Run(&mut remote_receiver), 719);
    assert_eq!(ordinary::ys_Run(), 735);
}}
"#
    );
    let code = format!(
        "{}\n{}\nmod consumer {{ {}\n{} }}\nmod authored_local {{ {}\n{} }}\nmod ordinary {{ {} }}\n{}\n{driver}",
        generated.authored.code,
        generated.bindings,
        consumer.authored.code,
        consumer.proxies.code,
        authored_local.authored.code,
        authored_local.proxies.code,
        ordinary.code,
        include_str!("fixtures/native_objects/transport.rs.txt")
    );
    let root = std::env::temp_dir().join(format!("yog-live-input-{}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let api = crates.join("yog-api").canonicalize().unwrap();
    let abi = crates.join("yog-abi").canonicalize().unwrap();
    fs::write(root.join("Cargo.toml"), format!("[package]\nname='native-object-live-input-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n", api.to_string_lossy(), abi.to_string_lossy())).unwrap();
    fs::copy(crates.join("../Cargo.lock"), root.join("Cargo.lock")).unwrap();
    fs::write(root.join("src/main.rs"), &code).unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("native-object-probe");
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", &target)
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        code
    );
    verify_separate_sdk_instances(&root, &api, &abi, &target, &generated, &ordinary);
    fs::remove_dir_all(root).unwrap();
}

/// Load two genuinely separate native libraries. Each links its own SDK
/// statics; only the transport ABI is shared by the test host.
fn verify_separate_sdk_instances(
    root: &Path,
    api: &Path,
    abi: &Path,
    target: &Path,
    provider: &yog_script_build::native::NativeObjectUnit,
    consumer: &yog_script_build::native::RustSource,
) {
    let provider_code = format!(
        "{}\n{}\n{}",
        provider.authored.code,
        provider.bindings,
        r#"
struct Demo;
impl yog_api::Mod for Demo {
    fn register(registry: &mut yog_api::Registry) {
        assert!(__yog_register_object_methods(registry));
        assert!(registry.__provide_bound_object_method_with::<NestedMap, i32>("IMapTransfer", "IMapTransfer::Apply(Dictionary):i32"));
    }
}
yog_api::export_mod!(Demo);
#[yog_api::yog_export]
fn open(value: i32) -> yog_api::ObjectLease {
    assert_eq!(value, 0);
    __yog_own_Receiver(YsReceiver::new()).publish("IUse").unwrap()
}
struct TargetContract;
impl yog_api::ObjectContract for TargetContract { const ID: &'static str = "ITarget"; }
type NestedMap = yog_api::MapArguments<yog_api::OptionalArgument<
    yog_api::ListArguments<yog_api::OptionalArgument<yog_api::LiveArgument<TargetContract>>>>>;
#[derive(yog_api::Schema)]
#[data(crate = "::yog_api::yog_data")]
struct Empty {}
#[yog_api::yog_export]
fn open_map() -> yog_api::ObjectLease {
    let mut bindings = yog_api::ObjectBindings::<()>::default();
    assert!(bindings.view("IMapTransfer"));
    assert!(bindings.bind("IMapTransfer", "IMapTransfer::Apply(Dictionary):i32",
        |_, values: <NestedMap as yog_api::ObjectArguments>::Local| {
            assert_eq!(values.len(), 4);
            assert!(values["comment"].is_none());
            assert!(values["_empty"].as_ref().unwrap().is_empty());
            let first = values["$source"].as_ref().unwrap()[0].as_ref().unwrap();
            let second = values["タグ\0"].as_ref().unwrap()[1].as_ref().unwrap();
            assert!(values["タグ\0"].as_ref().unwrap()[0].is_none());
            assert!(first.same_instance(second));
            assert!(first.remote_owner().is_some());
            first.call_method::<_, i32>("ITarget", "ITarget::Read():i32", Empty {}).unwrap() * 100
                + second.call_method::<_, i32>("ITarget", "ITarget::Read():i32", Empty {}).unwrap()
        }));
    yog_api::ObjectInstance::local((), &bindings).publish("IMapTransfer").unwrap()
}
"#
    );
    let consumer_code = format!(
        "{}\n{}",
        consumer.code,
        r#"
struct Demo;
impl yog_api::Mod for Demo {
    fn register(registry: &mut yog_api::Registry) {
        assert!(__yog_authored_owners::__yog_register_object_methods(registry));
    }
}
yog_api::export_mod!(Demo);
#[unsafe(no_mangle)]
pub extern "C" fn yog_test_run() -> i32 {
    std::panic::catch_unwind(ys_Run).unwrap_or(-1)
}
struct TargetContract;
impl yog_api::ObjectContract for TargetContract { const ID: &'static str = "ITarget"; }
type NestedMap = yog_api::MapArguments<yog_api::OptionalArgument<
    yog_api::ListArguments<yog_api::OptionalArgument<yog_api::LiveArgument<TargetContract>>>>>;
#[derive(yog_api::Schema)]
#[data(crate = "::yog_api::yog_data")]
struct Empty {}
#[unsafe(no_mangle)]
pub extern "C" fn yog_test_map_run() -> i32 {
    std::panic::catch_unwind(|| {
        let target = __yog_authored_owners::__yog_own_LocalTarget(YsLocalTarget::new());
        let lease = yog_api::call_export::<_, yog_api::ObjectLease>("test", "open_map", &Empty {}).unwrap();
        let receiver = yog_api::ObjectInstance::remote(yog_api::RemoteObject::adopt("test", lease).unwrap());
        let values = || std::collections::BTreeMap::from([
            ("$source".to_owned(), Some(vec![Some(target.clone())])),
            ("_empty".to_owned(), Some(vec![])),
            ("comment".to_owned(), None),
            ("タグ\0".to_owned(), Some(vec![None, Some(target.clone())])),
        ]);
        assert_eq!(receiver.call_method_with::<NestedMap, i32>("IMapTransfer", "IMapTransfer::Apply(Dictionary):i32", values()), Some(505));
        assert_eq!(receiver.call_method_with::<NestedMap, i32>("IMapTransfer", "IMapTransfer::Apply(Dictionary):i32", values()), Some(505));
        505
    }).unwrap_or(-1)
}
"#
    );
    for (name, code) in [("provider", provider_code), ("consumer", consumer_code)] {
        let directory = root.join(name);
        fs::create_dir_all(directory.join("src")).unwrap();
        fs::write(directory.join("Cargo.toml"), format!(
            "[package]\nname='yog-live-{name}'\nversion='0.1.0'\nedition='2024'\n[lib]\ncrate-type=['cdylib']\n[dependencies]\nyog-api={{path={:?}}}\n",
            api.to_string_lossy()
        )).unwrap();
        fs::write(directory.join("src/lib.rs"), code).unwrap();
    }
    fs::write(root.join("Cargo.toml"), format!(
        "[workspace]\nmembers=['provider','consumer']\nresolver='3'\n[package]\nname='native-object-live-input-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\nlibloading='0.9'\n",
        api.to_string_lossy(), abi.to_string_lossy()
    )).unwrap();
    let transport = include_str!("fixtures/native_objects/transport.rs.txt")
        .replace("static PROVIDERS:", "static CALLS: Mutex<Option<HashMap<u32, usize>>> = Mutex::new(None);\nstatic SPACES: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);\nstatic PROVIDERS:")
        .replace("Some(1i64).to_bytes()", "Some(SPACES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).to_bytes()")
        .replace("    let handler = PROVIDERS", "    *CALLS.lock().unwrap().get_or_insert_with(HashMap::new).entry(address).or_default() += 1;\n    let handler = PROVIDERS");
    fs::write(
        root.join("src/main.rs"),
        format!(
            "{transport}\n{}",
            include_str!("fixtures/native_objects/separate.rs.txt")
        ),
    )
    .unwrap();
    let cargo = || {
        let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        command.current_dir(root).env("CARGO_TARGET_DIR", target);
        command
    };
    let built = cargo()
        .args([
            "build",
            "--offline",
            "--quiet",
            "-p",
            "yog-live-provider",
            "-p",
            "yog-live-consumer",
        ])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let library = |name| {
        target.join("debug").join(format!(
            "{}yog_live_{name}{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        ))
    };
    let run = cargo()
        .args(["run", "--offline", "--quiet", "--"])
        .arg(library("provider"))
        .arg(library("consumer"))
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
