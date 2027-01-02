use super::*;
use std::collections::BTreeMap;
use yog_api::{import, yog_export};

#[yog_export]
struct Reply {
    #[data(rename = "amount-count")]
    amount: u64,
    #[data(default)]
    note: Option<String>,
}

#[yog_export]
struct Defaulted {
    #[data(default)]
    count: i32,
}

#[yog_export]
struct NestedResource {
    id: String,
    data: Vec<u8>,
}

#[yog_export]
struct NestedStack {
    resource: NestedResource,
    amount: u64,
}

#[yog_export]
struct NestedReply {
    stacks: Vec<NestedStack>,
}

#[yog_export]
struct BorrowedPoint {
    #[data(rename = "world-id")]
    world: String,
    x: i32,
}

#[yog_export]
struct BorrowedEnvelope {
    point: BorrowedPoint,
    sequence: u64,
}

#[yog_export]
struct ForwardPayload {
    data: Vec<u8>,
    metadata: Vec<(String, String)>,
}

#[yog_export]
enum ProbeMode {
    Idle,
    #[data(rename = "wire-active")]
    Active,
}

#[yog_export]
struct EnumRecord {
    mode: ProbeMode,
    position: u64,
}

#[yog_export]
#[data(tag = "case")]
enum ProbeChoice {
    Idle,
    #[data(rename = "signal-v2")]
    Signal {
        #[data(rename = "ch")]
        channels: u16,
        label: String,
    },
    Position(BorrowedPoint),
    Level(u8),
    Items(Vec<u64>),
}

import! {
    from "native-probe" {
        pub fn choice(value: ProbeChoice) -> std::result::Result<u64, String>;
        pub fn echo_choice(value: ProbeChoice) -> std::result::Result<ProbeChoice, String>;
        pub fn enum_value(mode: ProbeMode) -> std::result::Result<ProbeMode, String>;
        pub fn enum_record(value: EnumRecord) -> std::result::Result<Option<EnumRecord>, String>;

        pub fn received_payload() -> std::result::Result<Option<ForwardPayload>, String>;
        pub fn forward_payload(value: ForwardPayload) -> std::result::Result<u64, String>;
        pub fn lend_tuples(values: Vec<(u8, (u16, bool), String, u64)>) -> std::result::Result<u64, String>;
        pub fn lend_records(values: Vec<BorrowedEnvelope>) -> std::result::Result<u64, String>;
        pub fn tuple_pair(value: (u8, u64)) -> std::result::Result<u64, String>;
        pub fn tuple_nested(value: (String, (u16, bool), Option<u64>, BorrowedPoint), marker: String) -> std::result::Result<u64, String>;
        pub fn tuple_reply() -> std::result::Result<(u8, u64), String>;
        pub fn tuple_reply_nested() -> std::result::Result<(String, Vec<(u16, bool)>, BorrowedPoint, Option<u64>), String>;
        pub fn info(key: String) -> std::result::Result<Option<Reply>, String>;
        pub fn guessed() -> std::result::Result<Defaulted, String>;
        pub fn optional_text(value: Option<String>) -> std::result::Result<u64, String>;
        pub fn optional_scalar(value: Option<u64>, flag: Option<bool>) -> std::result::Result<u64, String>;
        pub fn scalar() -> std::result::Result<u64, String>;
        pub fn values() -> std::result::Result<Vec<u16>, String>;
        pub fn consume_values(values: Vec<u16>) -> std::result::Result<u64, String>;
        pub fn lend_i8(values: Vec<i8>) -> std::result::Result<i32, String>;
        pub fn lend_i16(values: Vec<i16>) -> std::result::Result<i32, String>;
        pub fn lend_i32(values: Vec<i32>) -> std::result::Result<i32, String>;
        pub fn lend_i64(values: Vec<i64>) -> std::result::Result<i32, String>;
        pub fn lend_u8(values: Vec<u8>) -> std::result::Result<i32, String>;
        pub fn lend_u32(values: Vec<u32>) -> std::result::Result<i32, String>;
        pub fn lend_u64(values: Vec<u64>) -> std::result::Result<i32, String>;
        pub fn lend_f32(values: Vec<f32>) -> std::result::Result<i32, String>;
        pub fn lend_f64(values: Vec<f64>) -> std::result::Result<i32, String>;
        pub fn lend_bool(values: Vec<bool>) -> std::result::Result<i32, String>;
        pub fn consume_nested(values: Vec<Vec<NestedStack>>, marker: String) -> std::result::Result<u64, String>;
        pub fn nullable_values(values: Option<Vec<u16>>) -> std::result::Result<u64, String>;
        pub fn nullable_nested(values: Option<Vec<Vec<NestedStack>>>, marker: String) -> std::result::Result<u64, String>;
        pub fn optional_values() -> std::result::Result<Option<Vec<Vec<NestedStack>>>, String>;
        pub fn network() -> std::result::Result<Option<NestedReply>, String>;
        pub fn nested(value: BorrowedEnvelope, marker: String) -> std::result::Result<Option<BorrowedEnvelope>, String>;
        pub fn forward(value: BorrowedEnvelope) -> std::result::Result<Option<BorrowedEnvelope>, String>;
    }
}

#[test]
fn exact_native_wire_keys_widths_and_transport() {
    let metadata = native_probe::__yog_import_metadata();
    let plan =
        NativeImportPlan::from_metadata(&metadata, "native-probe:info", "Imports", true).unwrap();
    assert!(
        plan.rust
            .contains("#[data(rename = \"amount-count\")]\n    pub part_0: u64")
    );
    assert!(plan.rust.contains("#[data(rename = \"note\", default)]"));
    assert!(plan.rust.contains("call_export_record_result::<_, ::std::option::Option<YogImportWire0<::std::string::String>>, ::std::string::String>"));
    assert!(plan.rust.contains("part_0: ::std::borrow::Cow<'_, str>"));
    assert!(plan.rust.contains("&part_0)"));
    let required =
        NativeImportPlan::from_metadata(&metadata, "native-probe:info", "Imports", false).unwrap();
    assert!(required.rust.contains(".expect("));
    let scalar =
        NativeImportPlan::from_metadata(&metadata, "native-probe:scalar", "Imports", true).unwrap();
    assert!(
        scalar
            .rust
            .contains("call_export_result::<_, u64, ::std::string::String>")
    );
    assert!(!scalar.rust.contains("call_export_record_result"));
}

#[test]
fn refused_provider_defaults_are_not_invented() {
    let metadata = native_probe::__yog_import_metadata();
    assert!(
        NativeImportPlan::from_metadata(&metadata, "native-probe:guessed", "Imports", true)
            .err()
            .unwrap()
            .contains("unsupported provider constraints")
    );
}

#[test]
fn verified_contract_attaches_to_an_authored_native_call() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64 Read(string key) {
        let reply = Imports.Info(key);
        if (reply == null) { return 1u64; }
        if (reply.IsErr()) { return 2u64; }
        let entry: Reply? = reply.Unwrap();
        if (entry == null) { return 3u64; }
        return entry.Amount;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:info",
        class_name: "Imports",
        optional_transport: true,
    };
    let output = lower_project_with_imports(&files, &[spec]).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("yog_verified_import_0::invoke"));
    assert!(output.code.contains("call_export_record_result"));
    assert!(output.code.contains(".part_0"));
    assert!(output.requires_sdk());
}

#[test]
fn verified_contract_rejects_authored_generated_file_collision() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Reply.ys",
        text: "public record Reply(i32 Amount);",
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:info",
        class_name: "Imports",
        optional_transport: true,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}

#[test]
fn verified_record_cannot_escape_a_direct_temporary_result() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64 Read(string key) {
        let entry = Imports.Info(key).Unwrap();
        if (entry == null) { return 0u64; }
        return entry.Amount;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:info",
        class_name: "Imports",
        optional_transport: false,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}

#[test]
fn verified_nested_paths_borrow_lists_and_preserve_element_widths() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Amount(i32 index) {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return 0u64; }
        let entry = reply.Unwrap();
        if (entry == null || index < 0 || index >= entry.Stacks.Count) { return 0u64; }
        return entry.Stacks[index].Amount;
    }
    public static bool IdMatches(i32 index, string wanted) {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return false; }
        let entry = reply.Unwrap();
        if (entry == null || index < 0 || index >= entry.Stacks.Count) { return false; }
        return entry.Stacks[index].Resource.Id == wanted;
    }
    public static u8 ByteAt(i32 index, i32 offset) {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return (u8)0; }
        let entry = reply.Unwrap();
        if (entry == null || index < 0 || index >= entry.Stacks.Count) { return (u8)0; }
        if (offset < 0 || offset >= entry.Stacks[index].Resource.Data.Count) { return (u8)0; }
        return entry.Stacks[index].Resource.Data[offset];
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:network",
        class_name: "Imports",
        optional_transport: true,
    };
    let output = lower_project_with_imports(&files, &[spec]).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("collection count exceeds i32"));
    assert!(output.code.contains("negative collection index"));
    assert!(output.code.contains(".as_str()"));
    assert!(!output.code.contains(".clone()"));
}

#[test]
fn verified_list_cannot_escape_into_an_owned_local() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static i32 Count() {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return -1; }
        let entry = reply.Unwrap();
        if (entry == null) { return 0; }
        let stacks = entry.Stacks;
        return stacks.Count;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:network",
        class_name: "Imports",
        optional_transport: true,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}

#[test]
fn verified_list_cannot_mutate_the_decoded_owner() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static i32 Count() {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return -1; }
        let entry = reply.Unwrap();
        if (entry == null) { return 0; }
        entry.Stacks.Clear();
        return entry.Stacks.Count;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:network",
        class_name: "Imports",
        optional_transport: true,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}

#[test]
fn verified_import_projection_can_return_optional_unsigned_value() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64? MaybeAmount(string key) {
        let reply = Imports.Info(key);
        if (reply == null || reply.IsErr()) { return null; }
        let entry = reply.Unwrap();
        if (entry == null) { return null; }
        return entry.Amount;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:info",
        class_name: "Imports",
        optional_transport: true,
    };
    let output = lower_project_with_imports(&files, &[spec]).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("Option<u64>"));
    assert!(output.code.contains("return None;"));
    assert!(output.code.contains("return Some("));
    assert!(output.requires_sdk());
}

#[test]
fn same_provider_imports_share_one_type_and_keep_distinct_native_adapters() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let imports = ["native-probe:info", "native-probe:scalar"].map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "NativeProbe",
        optional_transport: true,
    });
    let plans = imports
        .iter()
        .map(|spec| {
            NativeImportPlan::from_metadata(
                spec.metadata,
                spec.address,
                spec.class_name,
                spec.optional_transport,
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let generated = crate::native::project::import_declarations(&plans).unwrap();
    let class = &generated["NativeProbe.ys"];
    assert_eq!(class.matches("public class NativeProbe").count(), 1);
    assert!(class.contains("Info(") && class.contains("Scalar("));
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64 Read(string key) {
        let reply = NativeProbe.Info(key);
        if (reply == null || reply.IsErr()) { return 1u64; }
        let entry = reply.Unwrap();
        if (entry == null) { return 2u64; }
        return entry.Amount;
    }
    public static u64 Scalar() {
        let reply = NativeProbe.Scalar();
        if (reply == null || reply.IsErr()) { return 3u64; }
        return reply.Unwrap();
    }
}
"#,
    }];
    let output = lower_project_with_imports(&files, &imports).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("yog_verified_import_0::invoke"));
    assert!(output.code.contains("yog_verified_import_1::invoke"));
    assert!(output.requires_sdk());
    assert!(
        crate::native::project::import_declarations(&[
            NativeImportPlan::from_metadata(&metadata, "native-probe:info", "NativeProbe", true)
                .unwrap(),
            NativeImportPlan::from_metadata(&metadata, "native-probe:info", "NativeProbe", true)
                .unwrap()
        ])
        .unwrap_err()
        .contains("duplicate verified import method")
    );
}

#[test]
fn dependency_metadata_generates_supported_methods_without_manual_selections() {
    use crate::native::{NativeSource, ProjectImports};
    let metadata = native_probe::__yog_import_metadata();
    let mut imports = ProjectImports::default();
    imports.add_dependency("native-probe", &metadata).unwrap();
    let sources = imports.declarations();
    let class = sources["NativeProbe.ys"];
    assert!(class.contains("Info(") && class.contains("Scalar(") && class.contains("Network("));
    assert!(!class.contains("Guessed("));
    assert!(imports.unsupported().contains_key("native-probe:guessed"));
    assert!(
        imports
            .editor_sources()
            .iter()
            .any(|(name, source)| name.ends_with("/NativeProbe.g.ys") && source == class)
    );
    let output = imports
        .lower(&[NativeSource {
            name: "Caller.ys",
            text: r#"
mod Caller {
    public static u64 Scalar() {
        let reply = NativeProbe.Scalar();
        if (reply == null || reply.IsErr()) { return 3u64; }
        return reply.Unwrap();
    }
}
"#,
        }])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("yog_verified_import_"));
    assert!(output.requires_sdk());
    assert!(imports.add_dependency("wrong-provider", &metadata).is_err());
}

#[test]
fn editor_reads_only_the_current_generated_dependency_cache() {
    use crate::native::{DependencyImportSnapshot, ProjectImports};
    let root = std::env::temp_dir().join(format!(
        "yog-import-cache-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let obj = root.join(yog_ids::project::OBJ);
    std::fs::create_dir_all(&obj).unwrap();
    let config = "[mod]\nid='probe'\n[dependencies.exports]\nnative-probe='0.1.0'\n";
    let manifest = root.join(yog_ids::file::MANIFEST);
    let lock = obj.join("Cargo.lock");
    std::fs::write(&manifest, config).unwrap();
    std::fs::write(&lock, "resolved exact package identity").unwrap();
    let source = "namespace Probe; public interface ICounter<T> { T Next(T delta); }";
    let parsed = yog_script_analyze::parse("Counter.ys", source);
    let closed = yog_script_analyze::describe_object_interface(
        "Counter.ys",
        source,
        &parsed.file,
        &[],
        &yog_script_analyze::Type::Own("ICounter".into(), vec![yog_script_analyze::Type::I32]),
    )
    .unwrap();
    let mut metadata = native_probe::__yog_import_metadata();
    metadata.object_interfaces = Some(vec![closed.clone()]);
    let template = yog_script_analyze::describe_object_interface_template(
        "Counter.ys",
        source,
        &parsed.file,
        &[],
        "ICounter",
        1,
    )
    .unwrap();
    metadata.object_templates = Some(vec![template.clone()]);
    let make = || DependencyImportSnapshot {
        mod_id: "native-probe".into(),
        package_id: "registry#native-probe-0.1.0".into(),
        api_package_id: None,
        features: vec![],
        api_features: vec![],
        metadata: metadata.clone(),
    };
    DependencyImportSnapshot::write_cache(&root, vec![make()]).unwrap();
    let imports = ProjectImports::read_manifest(&root).unwrap();
    assert!(imports.declarations().contains_key("NativeProbe.ys"));
    let generated = "interfaces/ns-Probe/type-ICounter.1.ys";
    assert!(imports.declarations()[generated].contains("public interface ICounter<T>"));
    assert!(imports.editor_sources().iter().any(|(path, source)| {
        path.ends_with("interfaces/ns-Probe/type-ICounter.1.g.ys")
            && source == imports.declarations()[generated]
    }));

    let object = imports.object_imports("native-probe").unwrap();
    assert_eq!(object.view(&closed.identity), Some(&closed));
    assert_eq!(object.template(&template.identity), Some(&template));
    assert!(object.view(&template.identity).is_none());
    let slot = "Probe.ICounter<i32>::Next(i32):i32";
    assert_eq!(
        object.address(&closed.identity, slot),
        yog_ids::object_method_address("native-probe", &closed.identity, slot)
    );
    let mut imports = imports;
    let mut changed_template = metadata.clone();
    changed_template.object_templates = None;
    assert!(
        imports
            .add_dependency("native-probe", &changed_template)
            .is_err()
    );
    let mut altered = metadata.clone();
    altered.object_interfaces = None;
    assert!(imports.add_dependency("native-probe", &altered).is_err());
    assert_eq!(
        imports
            .object_imports("native-probe")
            .unwrap()
            .view(&closed.identity),
        Some(&closed)
    );
    std::fs::write(&lock, "changed resolution").unwrap();
    let stale = ProjectImports::read_manifest(&root).unwrap();
    assert!(stale.is_empty());
    assert!(stale.object_imports("native-probe").is_none());
    DependencyImportSnapshot::write_cache(&root, vec![make()]).unwrap();
    std::fs::write(&manifest, "[mod]\nid='probe'\n").unwrap();
    assert!(ProjectImports::read_manifest(&root).unwrap().is_empty());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn discovered_imports_without_calls_do_not_emit_dead_native_adapters() {
    use crate::native::{NativeSource, ProjectImports};
    let metadata = native_probe::__yog_import_metadata();
    let mut imports = ProjectImports::default();
    imports.add_dependency("native-probe", &metadata).unwrap();
    let output = imports
        .lower(&[NativeSource {
            name: "Caller.ys",
            text: r#"
mod Caller {
    public static u64 Scalar() {
        let reply = NativeProbe.Scalar();
        if (reply == null || reply.IsErr()) { return 3u64; }
        return reply.Unwrap();
    }
}
"#,
        }])
        .unwrap();
    assert_eq!(output.code.matches("mod yog_verified_import_").count(), 1);
    assert_eq!(
        output.prelude().matches("mod yog_verified_import_").count(),
        1
    );
    let fragments: Vec<_> = output.fragments().collect();
    assert_eq!(fragments.len(), 1);
    assert!(
        fragments[0].1.contains("yog_verified_import_")
            && !fragments[0].1.contains("mod yog_verified_import_")
    );
    assert!(imports.declarations()["NativeProbe.ys"].contains("Info("));
    let unused = imports
        .lower(&[NativeSource {
            name: "Unused.ys",
            text: "public sealed class Unused { public static i32 Value() => 5; }",
        }])
        .unwrap();
    assert!(!unused.code.contains("mod yog_verified_import_"));
    assert!(!unused.requires_sdk());
}

#[test]
fn verified_nested_request_borrows_text_but_reply_owns_it() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let plan =
        NativeImportPlan::from_metadata(&metadata, "native-probe:nested", "Imports", true).unwrap();
    assert!(plan.rust.contains("<Text: ::yog_api::yog_data::Schema>"));
    assert!(plan.rust.contains("#[data(rename = \"world-id\")]"));
    assert!(plan.rust.contains("::std::borrow::Cow<'_, str>"));
    assert!(plan.rust.contains("<::std::string::String>"));
    let source = NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static bool Match(string world, i32 x, u64 sequence, string marker) {
        let reply = Imports.Nested(new BorrowedEnvelope(new BorrowedPoint(world, x), sequence), marker);
        if (reply == null || reply.IsErr()) { return false; }
        let entry = reply.Unwrap();
        if (entry == null) { return false; }
        return entry.Point.World == world && entry.Point.X == x && entry.Sequence == sequence;
    }
}
"#,
    };
    let output = lower_project_with_imports(
        &[source],
        &[NativeImportSpec {
            metadata: &metadata,
            address: "native-probe:nested",
            class_name: "Imports",
            optional_transport: true,
        }],
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output.code.matches("::std::borrow::Cow::Borrowed(").count(),
        2
    );
    assert!(!output.code.contains(".to_owned()"));
    assert!(!output.code.contains(".clone()"));
}

#[test]
fn project_uses_one_native_carrier_for_shared_nested_record_contracts() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let imports = ["native-probe:nested", "native-probe:forward"].map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "NativeProbe",
        optional_transport: true,
    });
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64 Read(string world, i32 x, u64 sequence) {
        let a = NativeProbe.Nested(new BorrowedEnvelope(new BorrowedPoint(world, x), sequence), world);
        let b = NativeProbe.Forward(new BorrowedEnvelope(new BorrowedPoint(world, x), sequence));
        if (a == null || a.IsErr() || b == null || b.IsErr()) { return 0u64; }
        let first = a.Unwrap();
        let second = b.Unwrap();
        if (first == null || second == null) { return 0u64; }
        return first.Sequence + second.Sequence;
    }
}
"#,
    }];
    let output = lower_project_with_imports(&files, &imports).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        output
            .prelude()
            .matches("pub struct YogImportWireBorrowedPoint<")
            .count(),
        1
    );
    assert_eq!(
        output
            .prelude()
            .matches("pub struct YogImportWireBorrowedEnvelope<")
            .count(),
        1
    );
    assert_eq!(
        output
            .prelude()
            .matches("pub struct YogImportRequest<")
            .count(),
        1
    );
    assert_eq!(
        output
            .code
            .matches("yog_verified_records::YogImportWireBorrowedEnvelope {")
            .count(),
        2
    );
    assert!(output.code.contains("yog_verified_import_0::invoke"));
    assert!(output.code.contains("yog_verified_import_1::invoke"));
    assert!(!output.code.contains(".clone()") && !output.code.contains(".to_owned()"));
}

#[test]
fn one_constructed_record_local_is_reused_by_two_verified_imports() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let imports = ["native-probe:nested", "native-probe:forward"].map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "NativeProbe",
        optional_transport: true,
    });
    let text = r#"
mod Caller {
    public static u64 Read(string world, i32 x, u64 sequence) {
        let point = new BorrowedPoint(world, x);
        let value: BorrowedEnvelope = new BorrowedEnvelope(point, sequence);
        let a = NativeProbe.Nested(value, world);
        let b = NativeProbe.Forward(value);
        if (a == null || a.IsErr() || b == null || b.IsErr()) { return 0u64; }
        let first = a.Unwrap();
        let second = b.Unwrap();
        if (first == null || second == null || value.Point.World != world || point.X != x) { return 0u64; }
        return first.Sequence + second.Sequence + value.Sequence;
    }
}
"#;
    let compile = |text| {
        lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text,
            }],
            &imports,
        )
    };
    let output = compile(text).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output
            .prelude()
            .matches("pub struct YogImportWireBorrowedPoint<")
            .count(),
        1
    );
    assert_eq!(
        output
            .prelude()
            .matches("pub struct YogImportWireBorrowedEnvelope<")
            .count(),
        1
    );
    assert!(
        output
            .code
            .contains("let v_point = yog_verified_records::YogImportWireBorrowedPoint")
    );
    assert!(
        output
            .code
            .contains("let v_value = yog_verified_records::YogImportWireBorrowedEnvelope")
    );
    assert!(output.code.contains("::std::convert::AsRef::<str>::as_ref"));
    assert!(output.code.contains("yog_verified_import_0::invoke"));
    assert!(output.code.contains("yog_verified_import_1::invoke"));
    assert!(!output.code.contains(".clone()") && !output.code.contains(".to_owned()"));
    let mutable = text.replace("let point =", "let mut point =");
    let alias = text.replace(
        "let b = NativeProbe.Forward(value);",
        "let alias = value; let b = NativeProbe.Forward(alias);",
    );
    assert!(compile(&mutable).is_err());
    assert!(compile(&alias).is_err());
}

#[test]
fn constructed_record_without_provider_call_does_not_emit_unused_adapter() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let imports = [NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:nested",
        class_name: "NativeProbe",
        optional_transport: true,
    }];
    let output = lower_project_with_imports(
        &[NativeSource {
            name: "Caller.ys",
            text: r#"
mod Caller {
    public static bool Match(string world, i32 x, u64 sequence) {
        let value = new BorrowedEnvelope(new BorrowedPoint(world, x), sequence);
        return value.Point.World == world && value.Point.X == x && value.Sequence == sequence;
    }
}
"#,
        }],
        &imports,
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.requires_sdk());
    assert!(
        output
            .code
            .contains("pub struct YogImportWireBorrowedEnvelope")
    );
    assert!(
        output
            .code
            .contains("pub struct YogImportWireBorrowedPoint")
    );
    assert!(!output.code.contains("mod yog_verified_import_"));
    assert!(!output.code.contains("call_export_record_result"));
}

#[test]
fn imported_record_loans_cross_authored_domains_without_copy_or_escape() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let imports = ["native-probe:nested", "native-probe:forward"].map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "NativeProbe",
        optional_transport: true,
    });
    let caller = r#"mod Caller {
        public static u64 Read(string world, i32 x, u64 sequence) {
            let value = new BorrowedEnvelope(new BorrowedPoint(world,x),sequence);
            let a = Domain.Read(value, world);
            let b = Domain.Read(in value, world);
            let c = Domain.Read(new BorrowedEnvelope(new BorrowedPoint(world,x),sequence), world);
            return a + b + c;
        }
    }"#;
    let domain = r#"mod Domain {
        public static u64 Read(in BorrowedEnvelope value, string world) {
            if (value.Point.World != world) { return 0u64; }
            return ReadCore(in value, world);
        }
        private static u64 ReadCore(in BorrowedEnvelope value, string world) {
            let a = NativeProbe.Nested(value, world);
            let b = NativeProbe.Forward(value);
            if (a == null || b == null || a.IsErr() || b.IsErr()) { return 0u64; }
            return value.Sequence;
        }
    }"#;
    let compile = |domain| {
        lower_project_with_imports(
            &[
                NativeSource {
                    name: "Caller.ys",
                    text: caller,
                },
                NativeSource {
                    name: "Domain.ys",
                    text: domain,
                },
            ],
            &imports,
        )
    };
    let output = compile(domain).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.code.contains(
        "v_value: &yog_verified_records::YogImportWireBorrowedEnvelope<::std::borrow::Cow<'_, str>>"
    ));
    assert!(output.code.contains("ys_ReadCore(v_value, v_world)"));
    assert_eq!(
        output
            .code
            .matches("__yog_flat_ys_12_owner_Domain_Read(&v_value, v_world)")
            .count(),
        2
    );
    assert!(!output.code.contains(".clone()") && !output.code.contains(".to_owned()"));
    let escape = domain.replace(
        "return value.Sequence;",
        "let alias = value; return alias.Sequence;",
    );
    let mutation = domain.replace(
        "return value.Sequence;",
        "value = new BorrowedEnvelope(new BorrowedPoint(world, 0), 0u64); return value.Sequence;",
    );
    assert!(compile(&escape).is_err());
    assert!(compile(&mutation).is_err());
}

#[test]
fn imported_record_loans_and_nullable_results_cross_authored_class_methods() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let imports = ["native-probe:nested", "native-probe:forward"].map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "NativeProbe",
        optional_transport: true,
    });
    let caller = r#"public sealed class Caller {
        private readonly string _world;
        public Caller(string world) { _world = world; }
        public readonly u64 Read(i32 x, u64 sequence) {
            let item = new BorrowedEnvelope(new BorrowedPoint(_world,x),sequence);
            let a = ReadCore(item);
            let b = ReadCore(in item);
            return a + b;
        }
        private readonly u64 ReadCore(in BorrowedEnvelope item) => Domain.Read(item, _world);
        public readonly string? Error(i32 x, u64 sequence) {
            let item = new BorrowedEnvelope(new BorrowedPoint(_world,x),sequence);
            return Domain.Error(item, _world);
        }
    }"#;
    let domain = r#"mod Domain {
        public static u64 Read(in BorrowedEnvelope item, string world) {
            if (item.Point.World != world) { return 0u64; }
            let reply = NativeProbe.Nested(item, world);
            if (reply == null || reply.IsErr()) { return 0u64; }
            return item.Sequence;
        }
        public static string? Error(in BorrowedEnvelope item, string world) {
            let reply = NativeProbe.Nested(item, world);
            if (reply == null) { return "missing"; }
            return reply.ErrorOrNull();
        }
    }"#;
    let compile = |caller| {
        lower_project_with_imports(
            &[
                NativeSource {
                    name: "Caller.ys",
                    text: caller,
                },
                NativeSource {
                    name: "Domain.ys",
                    text: domain,
                },
            ],
            &imports,
        )
    };
    let output = compile(caller).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.code.contains(
        "v_item: &yog_verified_records::YogImportWireBorrowedEnvelope<::std::borrow::Cow<'_, str>>"
    ));
    assert_eq!(output.code.matches("self.ys_ReadCore(&v_item)").count(), 2);
    assert!(output.code.contains("v_item, self.f__world.as_str()"));
    assert!(output.code.contains("-> Option<String>"));
    assert!(!output.code.contains(".clone()") && !output.code.contains(".to_owned()"));
    assert!(
        compile(&caller.replace("return a + b;", "let alias = item; return alias.Sequence;"))
            .is_err()
    );
}

#[test]
fn verified_root_list_is_a_borrowed_exact_local() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let values =
        NativeImportPlan::from_metadata(&metadata, "native-probe:values", "Imports", false)
            .unwrap();
    assert!(
        values
            .rust
            .contains("call_export_list_result::<_, ::std::vec::Vec<u16>, ::std::string::String>")
    );
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static u16 Read(i32 index) {
        let result = Imports.Values();
        if (result.IsErr()) { return 0u16; }
        let items: List<u16> = result.Unwrap();
        if (items.Count <= index) { return 1u16; }
        return items[index];
    }
    public static u64 Nested(i32 index) {
        let result = Imports.OptionalValues();
        if (result == null || result.IsErr()) { return 0u64; }
        let items: List<List<NestedStack>>? = result.Unwrap();
        if (items == null || items.Count == 0) { return 1u64; }
        return items[0][index].Amount;
    }
}
"#,
    }];
    let specs = [
        NativeImportSpec {
            metadata: &metadata,
            address: "native-probe:values",
            class_name: "Imports",
            optional_transport: false,
        },
        NativeImportSpec {
            metadata: &metadata,
            address: "native-probe:optional_values",
            class_name: "Imports",
            optional_transport: true,
        },
    ];
    let code = lower_project_with_imports(&files, &specs)
        .unwrap_or_else(|e| panic!("{e:?}"))
        .code;
    assert!(code.contains("call_export_list_result"));
    assert!(code.contains(".len()"));
    assert!(code.contains(".part_1"));
    assert!(!code.contains(".clone()"));
}

#[test]
fn verified_root_list_cannot_escape_or_mutate() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs = [NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:values",
        class_name: "Imports",
        optional_transport: false,
    }];
    let plans =
        [
            NativeImportPlan::from_metadata(&metadata, "native-probe:values", "Imports", false)
                .unwrap(),
        ];
    let generated = crate::native::project::import_declarations(&plans).unwrap();
    let declarations: Vec<_> = generated
        .iter()
        .map(|(name, source)| {
            yog_script_analyze::declarations(name, source, yog_script_analyze::Env::default())
        })
        .collect();
    let others: Vec<_> = declarations.iter().map(Vec::as_slice).collect();
    for source in [
        "let items = Imports.Values().Unwrap(); return items[0];",
        "let result = Imports.Values(); let mut items = result.Unwrap(); items[0] = 2u16; return items[0];",
        "let result = Imports.Values(); let items = result.Unwrap(); let alias = move items; return alias[0];",
        "let result = Imports.Values(); let mut items = result.Unwrap(); items.Add(2u16); return items[0];",
    ] {
        let text = format!(
            "using System.Collections.Generic; mod Caller {{ public static u16 Read() {{ {source} }} }}"
        );
        let checked = yog_script_analyze::check_in(
            "Caller.ys",
            &text,
            yog_script_analyze::Env {
                others: &others,
                ..Default::default()
            },
        );
        assert!(
            !checked.problems.iter().any(yog_data::Diagnostic::is_error),
            "test source must be valid in the analyzer: {source}: {:?}",
            checked.problems
        );
        let files = [NativeSource {
            name: "Caller.ys",
            text: &text,
        }];
        assert!(
            lower_project_with_imports(&files, &specs).is_err(),
            "{source}"
        );
    }
}

#[test]
fn decoded_lists_are_lent_to_exact_provider_requests() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs = [
        "native-probe:values",
        "native-probe:consume_values",
        "native-probe:optional_values",
        "native-probe:consume_nested",
    ]
    .map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "Imports",
        optional_transport: false,
    });
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Run(string marker) {
        let result = Imports.Values();
        if (result.IsErr()) { return 0u64; }
        let values = result.Unwrap();
        let mut authored = new List<u16>();
        authored.Add((u16)17);
        let sent = Imports.ConsumeValues(in authored);
        if (sent.IsErr()) { return 5u64; }
        authored.Add((u16)19);
        if (authored.Count != 2) { return 6u64; }
        let forwarded = Imports.ConsumeValues(in values);
        if (forwarded.IsErr()) { return 1u64; }
        let nested = Imports.OptionalValues();
        if (nested.IsErr()) { return 2u64; }
        let rows: List<List<NestedStack>>? = nested.Unwrap();
        if (rows == null) { return 3u64; }
        let consumed = Imports.ConsumeNested(in rows, marker);
        if (consumed.IsErr()) { return 4u64; }
        return consumed.Unwrap() + forwarded.Unwrap();
    }
}
"#,
    }];
    let output = lower_project_with_imports(&files, &specs).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("Cow::Borrowed((v_values).as_slice())"));
    assert!(output.code.contains("Cow::Borrowed(&(v_authored)[..])"));
    assert!(output.code.contains("Vec::<u16>::new()"));
    assert!(
        output
            .code
            .contains("checked non-null Rust import compound")
    );
    assert!(output.prelude().contains("Cow<'_, [u16]>"));
    assert!(
        output
            .prelude()
            .contains("List0: ::yog_api::yog_data::Schema")
    );
    assert!(output.prelude().contains("Cow<'_, [::std::vec::Vec<"));
    assert!(!output.code.contains(".clone()") && !output.code.contains(".to_owned()"));
}

#[test]
fn authored_lists_lend_exact_scalar_storage() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    // Vec<u8> is an ordinary List<u8>; Raw bytes are a distinct schema.
    let cases = [
        "i8", "i16", "i32", "i64", "u8", "u32", "u64", "f32", "f64", "bool",
    ];
    for ty in cases {
        let address = format!("native-probe:lend_{ty}");
        let mut method = ty.to_owned();
        method.get_mut(0..1).unwrap().make_ascii_uppercase();
        let program = format!(
            r#"
using System.Collections.Generic;
mod Caller {{
    public static i32 Run({ty} first, {ty} second) {{
        let mut authored = new List<{ty}>();
        let empty = Imports.Lend{method}(in authored);
        if (empty.IsErr() || empty.Unwrap() != 0) {{ return -1; }}
        authored.Add(first);
        let one = Imports.Lend{method}(in authored);
        if (one.IsErr() || one.Unwrap() != 1) {{ return -2; }}
        authored.Add(second);
        let two = Imports.Lend{method}(in authored);
        if (two.IsErr() || authored.Count != 2) {{ return -3; }}
        return two.Unwrap();
    }}
}}
"#
        );
        let generated = lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text: &program,
            }],
            &[NativeImportSpec {
                metadata: &metadata,
                address: &address,
                class_name: "Imports",
                optional_transport: false,
            }],
        )
        .unwrap_or_else(|e| panic!("{ty}: {e:#?}"));
        assert!(
            generated.prelude().contains(&format!("Cow<'_, [{ty}]>")),
            "{ty}"
        );
        assert!(
            generated.code.contains(&format!("Vec::<{ty}>::new()")),
            "{ty}"
        );
        assert_eq!(
            generated
                .code
                .matches("Cow::Borrowed(&(v_authored)[..])")
                .count(),
            3,
            "{ty}"
        );
        assert!(
            !generated.code.contains(".clone()") && !generated.code.contains(".to_owned()"),
            "{ty}"
        );
    }
}

#[test]
fn nullable_scalar_requests_keep_null_separate_from_zero() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let output = lower_project_with_imports(
        &[NativeSource {
            name: "Caller.ys",
            text: r#"
mod Caller {
    public static u64 Run(u64? value, bool? flag) {
        let reply = Imports.OptionalScalar(value, flag);
        if (reply.IsErr()) { return 7u64; }
        return reply.Unwrap();
    }
    public static u64 Missing() {
        let reply = Imports.OptionalScalar(null, null);
        return reply.IsErr() ? 7u64 : reply.Unwrap();
    }
    public static u64 Zero() {
        let reply = Imports.OptionalScalar(0u64, false);
        return reply.IsErr() ? 7u64 : reply.Unwrap();
    }
}
"#,
        }],
        &[NativeImportSpec {
            metadata: &metadata,
            address: "native-probe:optional_scalar",
            class_name: "Imports",
            optional_transport: false,
        }],
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.code.contains("invoke(v_value, v_flag)"));
    assert!(output.code.contains("invoke(None, None)"));
    assert!(output.code.contains("invoke(Some("));
    assert!(output.prelude().contains("Option<u64>"));
    assert!(output.prelude().contains("Option<bool>"));
}

#[test]
fn nullable_text_requests_borrow_or_transfer_checked_storage() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let output = lower_project_with_imports(
        &[NativeSource {
            name: "Caller.ys",
            text: r#"
mod Caller {
    private static string? Source(bool present) {
        if (present) { return ""; }
        return null;
    }
    public static u64 Run(bool present, string text) {
        let value = Source(present);
        let first = Imports.OptionalText(value);
        let second = Imports.OptionalText(value);
        let third = Imports.OptionalText(Source(present));
        let fourth = Imports.OptionalText(text);
        let fifth = Imports.OptionalText(null);
        if (first.IsErr() || second.IsErr() || third.IsErr() || fourth.IsErr() || fifth.IsErr()) { return 7u64; }
        return first.Unwrap() + second.Unwrap() + third.Unwrap() + fourth.Unwrap() + fifth.Unwrap();
    }
}
"#,
        }],
        &[NativeImportSpec {
            metadata: &metadata,
            address: "native-probe:optional_text",
            class_name: "Imports",
            optional_transport: false,
        }],
    )
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output
            .code
            .matches("as_deref().map(::std::borrow::Cow::Borrowed)")
            .count(),
        2
    );
    assert!(output.code.contains(".map(::std::borrow::Cow::Owned)"));
    assert!(
        output
            .code
            .contains("Some(::std::borrow::Cow::Borrowed(v_text))")
    );
    assert!(output.code.contains("invoke(None)"));
    assert!(!output.code.contains(".clone()"));
}

#[test]
fn nullable_list_requests_lend_exact_storage_without_erasing_null() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs =
        ["nullable_values", "nullable_nested", "optional_values"].map(|name| NativeImportSpec {
            metadata: &metadata,
            address: match name {
                "nullable_values" => "native-probe:nullable_values",
                "nullable_nested" => "native-probe:nullable_nested",
                _ => "native-probe:optional_values",
            },
            class_name: "Imports",
            optional_transport: false,
        });
    let text = r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Read(u16 item, string marker) {
        let mut values = new List<u16>();
        let absent = Imports.NullableValues(null);
        let empty = Imports.NullableValues(in values);
        values.Add(item);
        let present = Imports.NullableValues(in values);
        let reply = Imports.OptionalValues();
        if (reply.IsErr()) { return 0u64; }
        let nested: List<List<NestedStack>>? = reply.Unwrap();
        let forwarded = Imports.NullableNested(in nested, marker);
        if (absent.IsErr() || empty.IsErr() || present.IsErr() || forwarded.IsErr()) { return 0u64; }
        return absent.Unwrap() + empty.Unwrap() + present.Unwrap() + forwarded.Unwrap();
    }
}
"#;
    let compile = |text| {
        lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text,
            }],
            &specs,
        )
    };
    let output = compile(text).unwrap_or_else(|e| panic!("{e:#?}")).code;
    assert!(output.contains("::std::option::Option<::std::borrow::Cow<'_, [u16]>>"));
    assert!(output.contains("Some(::std::borrow::Cow::Borrowed(&(v_values)[..]))"));
    assert!(
        output.contains("(v_nested).map(|list| ::std::borrow::Cow::Borrowed(list.as_slice()))")
    );
    assert!(output.contains("::invoke(None)"));
    assert!(!output.contains(".clone()"));
    let mismatch = text
        .replace("new List<u16>()", "new List<u32>()")
        .replace("values.Add(item)", "values.Add((u32)item)");
    assert!(compile(&mismatch).is_err());
}

#[test]
fn tuple_requests_use_positional_native_storage_and_exact_shapes() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs =
        ["native-probe:tuple_pair", "native-probe:tuple_nested"].map(|address| NativeImportSpec {
            metadata: &metadata,
            address,
            class_name: "Imports",
            optional_transport: false,
        });
    let output = lower_project_with_imports(
        &[NativeSource { name: "Caller.ys", text: r#"
mod Caller {
    public static u64 Run(u8 tag, u64 value, u16 level, bool active, u64? sequence, string marker) {
        let single = Imports.TuplePair((tag, value));
        let nested = Imports.TupleNested((marker, (level, active), sequence, new BorrowedPoint(marker, 12)), marker);
        if (single.IsErr() || nested.IsErr()) { return 7u64; }
        return single.Unwrap() + nested.Unwrap();
    }
}
"# }], &specs
    ).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.code.contains("invoke((v_tag, v_value))"));
    assert!(output.code.contains("Cow::Borrowed(v_marker)"));
    assert!(output.code.contains("(v_level, v_active)"));
    assert!(output.prelude().contains("part_0: (u8, u64)"));
    assert!(!output.code.contains(".clone()") && !output.code.contains(".to_owned()"));
    let reply =
        NativeImportPlan::from_metadata(&metadata, "native-probe:tuple_reply", "Imports", false)
            .unwrap();
    assert!(reply.rust.contains("call_export_result::<_, (u8, u64),"));
    use yog_api::yog_data::Schema;
    let mut invalid = metadata;
    let request = invalid
        .requests
        .iter_mut()
        .find(|r| r.address == "native-probe:tuple_pair")
        .unwrap();
    let RustLayout::Tuple { items } = &mut request.parameters[0].layout else {
        panic!("tuple");
    };
    items[0].shape = u64::shape().describe();
    let malformed =
        NativeImportPlan::from_metadata(&invalid, "native-probe:tuple_pair", "Imports", false);
    assert!(malformed.is_err());
}

#[test]
fn tuple_replies_use_checked_lexical_projections() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs = [
        "native-probe:tuple_reply",
        "native-probe:tuple_reply_nested",
    ]
    .map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "Imports",
        optional_transport: false,
    });
    let text = r#"
mod Caller {
    public static u64 Run(string marker) {
        let reply = Imports.TupleReply();
        let other = Imports.TupleReplyNested();
        if (reply.IsErr() || other.IsErr()) { return 7u64; }
        let pair = reply.Unwrap();
        let nested = other.Unwrap();
        if (nested.Item1 != marker || nested.Item2.Count != 1 || !nested.Item2[0].Item2) { return 8u64; }
        let optional = nested.Item4;
        return pair.Item2 + (u64)pair.Item1 + (u64)nested.Item2[0].Item1 + (optional ?? 0u64);
    }
}
"#;
    let compile = |text| {
        lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text,
            }],
            &specs,
        )
    };
    let output = compile(text).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.code.contains("(v_pair).1"));
    assert!(output.code.contains("(v_nested).1"));
    assert!(!output.code.contains(".clone()"));
    assert!(compile(&text.replace("let pair =", "let mut pair =")).is_err());
}

#[test]
fn verified_record_collections_are_lent_without_copying_elements() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs = [
        "native-probe:received_payload",
        "native-probe:forward_payload",
    ]
    .map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "Imports",
        optional_transport: true,
    });
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static bool Forward() {
        let reply = Imports.ReceivedPayload();
        if (reply == null || reply.IsErr()) { return false; }
        let payload = reply.Unwrap();
        if (payload == null) { return false; }
        let direct = Imports.ForwardPayload(payload);
        if (direct == null || direct.IsErr()) { return false; }
        let copy = new ForwardPayload(payload.Data, payload.Metadata);
        let indirect = Imports.ForwardPayload(copy);
        if (indirect == null || indirect.IsErr()) { return false; }
        return direct.Unwrap() == indirect.Unwrap() && copy.Metadata[0].Item1 == payload.Metadata[0].Item1;
    }
    public static bool Authored(string label) {
        let mut data = new List<u8>();
        data.Add(255u8);
        let mut metadata = new List<(string, string)>();
        metadata.Add(("key", label));
        metadata.Insert(0, ("", "value"));
        metadata.Reverse();
        metadata.RemoveAt(1);
        let payload = new ForwardPayload(move data, move metadata);
        let reply = Imports.ForwardPayload(payload);
        return reply != null && !reply.IsErr();
    }
}
"#,
    }];
    let output = lower_project_with_imports(&files, &specs).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output
            .code
            .matches("pub struct YogImportWireForwardPayload")
            .count(),
        1
    );
    assert!(output.code.contains("Cow<'_, [u8]>"));
    assert!(
        output
            .code
            .contains("Cow<'_, [(::std::string::String, ::std::string::String)]>")
    );
    assert!(
        output
            .code
            .contains("Vec<(::std::string::String, ::std::string::String)>")
    );
    assert!(output.code.contains("Cow::<[u8]>::Owned(v_data)"));
    assert!(
        output
            .code
            .contains("Cow::<[(::std::string::String, ::std::string::String)]>::Owned(v_metadata)")
    );
    assert!(!output.code.contains(".clone()"));
}

#[test]
fn authored_tuple_lists_lend_exact_nested_storage() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs = [NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:lend_tuples",
        class_name: "Imports",
        optional_transport: false,
    }];
    let program = r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Run(string text) {
        let mut values = new List<(u8, (u16, bool), string, u64)>();
        values.Add((255u8, (65535u16, true), text, 18446744073709551615u64));
        let reply = Imports.LendTuples(in values);
        if (reply.IsErr()) { return 0u64; }
        values.Clear();
        let empty = Imports.LendTuples(in values);
        if (empty.IsErr()) { return 0u64; }
        return empty.Unwrap();
    }
}
"#;
    let generate = |text: &str| {
        lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text,
            }],
            &specs,
        )
    };
    let output = generate(program).unwrap_or_else(|e| panic!("{e:#?}"));
    let tuple = "(u8, (u16, bool), ::std::string::String, u64)";
    assert!(output.code.contains(&format!("Vec::<{tuple}>::new()")));
    assert!(output.code.contains("Cow::Borrowed(&(v_values)[..])"));
    assert_eq!(
        output
            .code
            .matches("Cow::Borrowed(&(v_values)[..])")
            .count(),
        2
    );
    assert!(!output.code.contains(".clone()"));
    // Reading owned text-bearing tuple elements as values would escape the list.
    let escape = program.replace("values.Clear();", "let item = values[0]; values.Clear();");
    assert!(generate(&escape).is_err());
    let wrong_pass = program.replace("LendTuples(in values)", "LendTuples(move values)");
    assert!(generate(&wrong_pass).is_err());
}

#[test]
fn tagged_enum_payloads_share_the_checked_native_carrier() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs =
        ["native-probe:choice", "native-probe:echo_choice"].map(|address| NativeImportSpec {
            metadata: &metadata,
            address,
            class_name: "Imports",
            optional_transport: false,
        });
    let plan =
        NativeImportPlan::from_metadata(&metadata, specs[1].address, "Imports", false).unwrap();
    assert!(plan.rust.contains("tag = \"case\""));
    assert!(plan.rust.contains("Case1 {"));
    assert!(plan.rust.contains("Case3(u8)"));
    assert!(plan.rust.contains("canonical_export_enum::<Self>"));
    let program = r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Run(string name) {
        let signal = Imports.Choice(ProbeChoice.Signal((u16)9, name)).Unwrap();
        let point = Imports.Choice(ProbeChoice.Position(new BorrowedPoint(name, -17))).Unwrap();
        let numeric = Imports.Choice(ProbeChoice.Level((u8)255)).Unwrap();
        let empty = Imports.Choice(ProbeChoice.Idle).Unwrap();
        return signal + point + numeric + empty;
    }
}
"#;
    let generate = |text: &str| {
        lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text,
            }],
            &specs,
        )
    };
    let output = generate(program).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output
            .code
            .matches("pub enum YogImportWireProbeChoice")
            .count(),
        1
    );
    assert!(
        output
            .code
            .contains("YogImportWireProbeChoice::Case1 { part_0:")
    );
    assert!(output.code.contains("YogImportWireProbeChoice::Case2("));
    assert!(output.code.contains("YogImportWireProbeChoice::Case3("));
    assert!(!output.code.contains(".clone()"));
    assert!(
        generate(&program.replace("ProbeChoice.Level((u8)255)", "ProbeChoice.Level((u16)255)"))
            .is_err()
    );
    let roundtrip = program.replace(
        "let numeric = Imports.Choice(ProbeChoice.Level((u8)255)).Unwrap();",
        "let choice = Imports.EchoChoice(ProbeChoice.Level((u8)255)).Unwrap(); let numeric = Imports.Choice(move choice).Unwrap();",
    );
    let output = generate(&roundtrip).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!output.code.contains(".clone()"));
    assert!(output.code.contains("Ok(value) => value"));
    let borrowed = roundtrip.replace(
        "let choice = Imports.EchoChoice(ProbeChoice.Level((u8)255)).Unwrap();",
        "let reply = Imports.EchoChoice(ProbeChoice.Level((u8)255)); let choice = reply.Unwrap();",
    );
    assert!(generate(&borrowed).is_err());
    assert!(generate(&roundtrip.replace("move choice", "choice")).is_err());
}

#[test]
fn exact_unit_enum_contracts_use_wire_keys_and_shared_nominal_type() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs =
        ["native-probe:enum_value", "native-probe:enum_record"].map(|address| NativeImportSpec {
            metadata: &metadata,
            address,
            class_name: "Imports",
            optional_transport: false,
        });
    let plan =
        NativeImportPlan::from_metadata(&metadata, specs[0].address, "Imports", false).unwrap();
    assert_eq!(plan.generated.binding.enums.len(), 1);
    assert_eq!(
        plan.generated.binding.enums[0].source(),
        "public enum ProbeMode { Idle, Active }\n"
    );
    assert!(plan.rust.contains("#[data(rename = \"wire-active\")]"));
    let program = r#"
mod Caller {
    public static bool Run() {
        let active = true ? ProbeMode.Active : ProbeMode.Idle;
        let reply = Imports.EnumValue(active);
        if (reply.IsErr()) { return false; }
        let mode = reply.Unwrap();
        if (mode != ProbeMode.Active) { return false; }
        let replyRecord = Imports.EnumRecord(new EnumRecord(mode, 18446744073709551615u64));
        if (replyRecord.IsErr()) { return false; }
        let value = replyRecord.Unwrap();
        if (value == null) { return false; }
        return value.Mode == ProbeMode.Active && value.Position == 18446744073709551615u64;
    }
}
"#;
    let generate = |text: &str| {
        lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text,
            }],
            &specs,
        )
    };
    let output = generate(program).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output
            .code
            .matches("pub enum YogImportWireProbeMode")
            .count(),
        1
    );
    assert!(output.code.contains("YogImportWireProbeMode::Case1"));
    assert!(!output.code.contains(".clone()"));
    assert!(generate(&program.replace("ProbeMode.Active", "ProbeMode.Unknown")).is_err());
}

#[test]
fn authored_record_lists_lend_exact_owned_storage() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let specs = [NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:lend_records",
        class_name: "Imports",
        optional_transport: false,
    }];
    let program = r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Run(string world) {
        let mut values = new List<BorrowedEnvelope>();
        values.Add(new BorrowedEnvelope(new BorrowedPoint(world, -64), 18446744073709551615u64));
        values.Insert(0, new BorrowedEnvelope(new BorrowedPoint("λ", 30000000), 0u64));
        let reply = Imports.LendRecords(in values);
        if (reply.IsErr()) { return 0u64; }
        values.Clear();
        let empty = Imports.LendRecords(in values);
        if (empty.IsErr()) { return 0u64; }
        return empty.Unwrap();
    }
}
"#;
    let generate = |text: &str| {
        lower_project_with_imports(
            &[NativeSource {
                name: "Caller.ys",
                text,
            }],
            &specs,
        )
    };
    let output = generate(program).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(output.code.contains(
        "Vec::<yog_verified_records::YogImportWireBorrowedEnvelope<::std::string::String>>::new()"
    ));
    assert_eq!(
        output
            .code
            .matches("Cow::Borrowed(&(v_values)[..])")
            .count(),
        2
    );
    assert!(!output.code.contains(".clone()"));
    let escape = program.replace(
        "values.Clear();",
        "let escaped = values[0]; values.Clear();",
    );
    assert!(generate(&escape).is_err());
}

fn object_template(
    source: &str,
    name: &str,
    arity: usize,
) -> yog_script_analyze::ObjectInterfaceTemplate {
    let file = "Contract.ys";
    let parsed = yog_script_analyze::parse(file, source);
    yog_script_analyze::describe_object_interface_template(
        file,
        source,
        &parsed.file,
        &[],
        name,
        arity,
    )
    .unwrap()
}

fn object_only(
    templates: Vec<yog_script_analyze::ObjectInterfaceTemplate>,
) -> yog_codegen_ys::interop::ImportMetadata {
    let mut metadata = native_probe::__yog_import_metadata();
    metadata.contracts.clear();
    metadata.requests.clear();
    metadata.result_contracts.clear();
    metadata.result_layouts.clear();
    metadata.object_interfaces = None;
    metadata.object_templates = Some(templates);
    metadata
}

#[test]
fn object_declarations_are_shared_by_import_snapshot_and_native_check() {
    use crate::native::{NativeSource, ProjectImports};
    let template = object_template(
        "namespace Probe; public interface ICounter<T> { T Next(T delta); }",
        "ICounter",
        1,
    );
    let metadata = object_only(vec![template.clone()]);
    let mut imports = ProjectImports::default();
    imports.add_dependency("counter", &metadata).unwrap();
    assert!(!imports.is_empty());
    let path = "interfaces/ns-Probe/type-ICounter.1.ys";
    let declaration = imports.declarations()[path].to_owned();
    assert_eq!(imports.declarations().len(), 1);
    assert_eq!(object_template(&declaration, "ICounter", 1), template);

    // Re-importing the same type through another resolved provider does not
    // manufacture another nominal declaration or live transport.
    imports.add_dependency("other-counter", &metadata).unwrap();
    assert_eq!(imports.declarations().len(), 1);
    assert_eq!(imports.declarations()[path], declaration);
    let output = imports
        .lower(&[NativeSource {
            name: "Unused.ys",
            text: "mod Unused { public static i32 Run() => 5; }",
        }])
        .unwrap();
    assert!(!output.code.contains("ICounter"));
    assert!(!output.requires_sdk());

    let collision = imports.lower(&[NativeSource {
        name: path,
        text: "mod Unused { public static i32 Run() => 5; }",
    }]);
    assert!(collision.is_err());
    let shadowed = imports.lower(&[NativeSource {
        name: "Counter.ys",
        text: "namespace Other; public interface ICounter<T> { T Next(T delta); }",
    }]);
    assert!(
        shadowed.is_err(),
        "authored interface must not shadow the canonical import"
    );
    let live_call = imports.lower(&[NativeSource {
        name: "Caller.ys", text: "using Probe; mod Caller { public static i32 Run(ICounter<i32> counter) { return counter.Next(3); } }",
    }]);
    assert!(
        live_call.is_err(),
        "declaration alone cannot authorize an object call"
    );
}

#[test]
fn object_declaration_conflicts_are_transactional_and_sdk_is_not_redeclared() {
    use crate::native::ProjectImports;
    let sdk = object_template("", "ICollection", 1);
    let custom = object_template(
        "namespace System.Custom; public interface IWidget { i32 Count(); }",
        "IWidget",
        0,
    );
    let mut imports = ProjectImports::default();
    imports
        .add_dependency("widgets", &object_only(vec![sdk.clone(), custom.clone()]))
        .unwrap();
    assert_eq!(imports.declarations().len(), 1);
    assert!(
        imports
            .declarations()
            .contains_key("interfaces/ns-System/ns-Custom/type-IWidget.0.ys")
    );
    let old = imports
        .declarations()
        .into_iter()
        .map(|(n, s)| (n.to_owned(), s.to_owned()))
        .collect::<BTreeMap<_, _>>();
    let mut altered = custom.clone();
    altered.members[0].result = "i64".into();
    assert!(
        imports
            .add_dependency("conflicting", &object_only(vec![altered]))
            .is_err()
    );
    assert!(imports.object_imports("conflicting").is_none());
    let mut malformed_sdk = sdk;
    malformed_sdk.members[0].result = "i64".into();
    assert!(
        imports
            .add_dependency("bad-sdk", &object_only(vec![malformed_sdk]))
            .is_err()
    );
    let distinct = object_template(
        "namespace Other; public interface IWidget { i32 Count(); }",
        "IWidget",
        0,
    );
    let error = imports
        .add_dependency("other-widgets", &object_only(vec![distinct]))
        .unwrap_err();
    assert!(error.contains("ambiguous dependency interface identity"));
    let different_arity = object_template(
        "namespace Other; public interface IWidget<T> { i32 Count(); }",
        "IWidget",
        1,
    );
    assert!(
        imports
            .add_dependency("generic-other", &object_only(vec![different_arity]))
            .is_err()
    );
    let sdk_shadow = object_template(
        "namespace Other; public interface ICollection { i32 Count(); }",
        "ICollection",
        0,
    );
    assert!(
        imports
            .add_dependency("sdk-shadow", &object_only(vec![sdk_shadow]))
            .is_err()
    );

    assert_eq!(
        imports
            .declarations()
            .into_iter()
            .map(|(n, s)| (n.to_owned(), s.to_owned()))
            .collect::<BTreeMap<_, _>>(),
        old
    );
}

#[test]
fn closed_object_imports_must_match_the_checked_qualified_slots() {
    use crate::native::{NativeSource, ProjectImports};
    let source = r#"
namespace Probe;
public interface IBase<T> { T Current { get; set; } T Next(T delta); }
public interface ICounter : IBase<i32> { i64 Next(i64 delta); }
"#;
    let parsed = yog_script_analyze::parse("Counter.ys", source);
    let template = |name, arity| object_template(source, name, arity);
    let valid = yog_script_analyze::describe_object_interface(
        "Counter.ys",
        source,
        &parsed.file,
        &[],
        &yog_script_analyze::Type::own("ICounter"),
    )
    .unwrap();
    let mut metadata = object_only(vec![template("ICounter", 0), template("IBase", 1)]);
    let authored = [NativeSource {
        name: "Unused.ys",
        text: "mod Unused { public static i32 Run() => 5; }",
    }];
    let lower = |view| metadata_with_view(&metadata, view).lower(&authored);
    assert!(lower(valid.clone()).is_ok());
    let mut reordered = valid.clone();
    reordered.members.reverse();
    assert!(
        lower(reordered).is_ok(),
        "physical metadata order is not member identity"
    );
    let mut missing = valid.clone();
    missing.members.pop();
    assert!(lower(missing).is_err());
    let mut wrong_slot = valid.clone();
    let member = wrong_slot
        .members
        .iter_mut()
        .find(|m| m.declared_by == "Probe.IBase<i32>")
        .unwrap();
    member.declared_by = "Probe.IBase<i64>".into();
    assert!(lower(wrong_slot).is_err());
    let mut wrong_result = valid.clone();
    wrong_result.members[0].result = "i8".into();
    assert!(lower(wrong_result).is_err());
    let mut wrong_receiver = valid.clone();
    wrong_receiver.identity = "Other.ICounter".into();
    assert!(lower(wrong_receiver).is_err());

    // SDK-only closed views have no generated declaration to trigger checking.
    let sdk = yog_script_analyze::describe_object_interface(
        "Sdk.ys",
        "",
        &yog_script_analyze::parse("Sdk.ys", "").file,
        &[],
        &yog_script_analyze::Type::Own("ICollection".into(), vec![yog_script_analyze::Type::I32]),
    )
    .unwrap();
    metadata.object_templates = None;
    assert!(
        metadata_with_view(&metadata, sdk.clone())
            .lower(&authored)
            .is_ok()
    );
    let mut wrong_sdk = sdk;
    wrong_sdk.members.clear();
    assert!(
        metadata_with_view(&metadata, wrong_sdk)
            .lower(&authored)
            .is_err()
    );

    fn metadata_with_view(
        metadata: &yog_codegen_ys::interop::ImportMetadata,
        view: yog_script_analyze::ObjectInterface,
    ) -> ProjectImports {
        let mut metadata = metadata.clone();
        metadata.object_interfaces = Some(vec![view]);
        let mut imports = ProjectImports::default();
        imports.add_dependency("counter", &metadata).unwrap();
        imports
    }
}

import! {
    from "map-probe" {
        pub fn values() -> std::result::Result<std::collections::HashMap<String, u64>, String>;
        pub fn consume(values: std::collections::HashMap<String, u64>) -> std::result::Result<u64, String>;
        pub fn nested() -> std::result::Result<BTreeMap<String, Vec<u64>>, String>;
        pub fn consume_nested(values: BTreeMap<String, Vec<u64>>) -> std::result::Result<u64, String>;
    }
}

#[test]
fn verified_root_maps_lend_decoded_and_authored_storage() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = map_probe::__yog_import_metadata();
    let specs = [
        "map-probe:values",
        "map-probe:consume",
        "map-probe:nested",
        "map-probe:consume_nested",
    ]
    .map(|address| NativeImportSpec {
        metadata: &metadata,
        address,
        class_name: "Imports",
        optional_transport: false,
    });
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Run(string key) {
        let reply = Imports.Values();
        if (reply.IsErr()) { return 0u64; }
        let values = reply.Unwrap();
        if (values.Count == 0) { return 1u64; }
        let forwarded = Imports.Consume(in values);
        if (forwarded.IsErr()) { return 2u64; }
        let mut authored = new Dictionary<string, u64>();
        authored.Add(key, 17u64);
        let sent = Imports.Consume(in authored);
        if (sent.IsErr()) { return 3u64; }
        let nested = Imports.Nested();
        if (nested.IsErr()) { return 4u64; }
        let rows = nested.Unwrap();
        if (rows.Count == 0) { return 5u64; }
        let nestedSent = Imports.ConsumeNested(in rows);
        if (nestedSent.IsErr()) { return 6u64; }
        return values[key] + forwarded.Unwrap() + sent.Unwrap() + rows[key][0] + nestedSent.Unwrap();
    }
}
"#,
    }];
    let output = lower_project_with_imports(&files, &specs).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("Cow::Borrowed"));
    assert!(output.code.contains("HashMap"));
    assert!(!output.code.contains(".clone()"));
    assert!(output.prelude().contains("call_export_result"));
}
