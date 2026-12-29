use super::*;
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

import! {
    from "native-probe" {
        pub fn info(key: String) -> std::result::Result<Option<Reply>, String>;
        pub fn guessed() -> std::result::Result<Defaulted, String>;
        pub fn scalar() -> std::result::Result<u64, String>;
        pub fn network() -> std::result::Result<Option<NestedReply>, String>;
        pub fn nested(value: BorrowedEnvelope, marker: String) -> std::result::Result<Option<BorrowedEnvelope>, String>;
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
    let make = || DependencyImportSnapshot {
        mod_id: "native-probe".into(),
        package_id: "registry#native-probe-0.1.0".into(),
        api_package_id: None,
        features: vec![],
        api_features: vec![],
        metadata: native_probe::__yog_import_metadata(),
    };
    DependencyImportSnapshot::write_cache(&root, vec![make()]).unwrap();
    let imports = ProjectImports::read_manifest(&root).unwrap();
    assert!(imports.declarations().contains_key("NativeProbe.ys"));
    std::fs::write(&lock, "changed resolution").unwrap();
    assert!(ProjectImports::read_manifest(&root).unwrap().is_empty());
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
